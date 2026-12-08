//! The CLI sign-in dialog, the shell port of the reference's
//! `CliSignInDialog` (src/workbench/CliSignInDialog.tsx:79): an interactive
//! sign-in flow (`copilot login`, `codex login`, `gh auth login`, …) in an
//! IDE-managed PTY. The host op `agent_login_spawn` / `agent_gh_login_spawn`
//! (ide-host ops/agent.rs:316/:334) starts the PTY and streams
//! `AgentLoginEvent`s (Output chunks, then Exited with the code); typed keys
//! go back through `term_write`, Done/Cancel stop it through `term_kill`.
//!
//! The device-authorization banner (CliSignInDialog.tsx:337-363) parses the
//! one-time code and verification URL out of the PTY's text
//! (`parseDeviceCodePrompt`, deviceCode.ts); the shell keeps the same
//! simplified extraction the TS regex family performs: a labeled one-time
//! code (XXXX-XXXX) and an https URL on a device-login path, from the last
//! 16k chars with ANSI noise stripped.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, px,
};
use ide_agent::AgentLoginEvent;
use ide_gpui::platform::i18n;

/// What the dialog signs in to (`SignInTarget`, CliSignInDialog.tsx:20).
#[derive(Clone, Debug, PartialEq)]
pub enum SignInTarget {
    /// Agent `id` named `name`.
    Agent { id: String, name: String },
    /// GitHub CLI (`gh auth login`).
    Gh,
}

impl SignInTarget {
    /// The dialog title: "Sign In to <name>" / "Sign In to GitHub CLI".
    pub fn title_key(&self) -> String {
        match self {
            SignInTarget::Agent { name, .. } => name.clone(),
            SignInTarget::Gh => "GitHub CLI".to_string(),
        }
    }
}

/// The extracted device-authorization prompt (`DeviceCodePrompt`,
/// deviceCode.ts:45): a one-time code and where to enter it.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceCodePrompt {
    pub code: String,
    pub url: String,
}

/// The rolling output window the parser reads (`appendLoginOutput`,
/// deviceCode.ts:56): the last 16k chars.
pub const MAX_BUFFER_CHARS: usize = 16_384;

/// Appends a chunk to the rolling buffer.
pub fn append_login_output(previous: &str, chunk: &str) -> String {
    let next = format!("{previous}{chunk}");
    if next.len() > MAX_BUFFER_CHARS {
        let cut = next.len() - MAX_BUFFER_CHARS;
        // Cut on a char boundary, not mid-codepoint.
        let mut idx = cut;
        while idx < next.len() && !next.is_char_boundary(idx) {
            idx += 1;
        }
        next[idx..].to_string()
    } else {
        next
    }
}

/// Strips the ANSI/OSC noise a CLI paints with (`cleanTerminalOutput`,
/// deviceCode.ts:35): OSC 8 hyperlinks keep their URI, other OSCs, SGR and
/// CSI sequences go, control characters become spaces.
pub fn clean_terminal_output(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == '\x1b' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                ']' => {
                    // OSC: keep a hyperlink's URI, drop the rest.
                    let mut j = i + 2;
                    let mut semis = 0;
                    let mut uri_start = None;
                    while j < bytes.len()
                        && bytes[j] != '\x07'
                        && !(bytes[j] == '\x1b' && j + 1 < bytes.len() && bytes[j + 1] == '\\')
                    {
                        if bytes[j] == ';' {
                            semis += 1;
                            if semis == 2 {
                                uri_start = Some(j + 1);
                            }
                        }
                        j += 1;
                    }
                    if let Some(start) = uri_start
                        && j > start
                    {
                        let uri: String = bytes[start..j].iter().collect();
                        if uri.starts_with("http") {
                            out.push(' ');
                            out.push_str(&uri);
                            out.push(' ');
                        }
                    }
                    i = j + 1;
                    continue;
                }
                '[' => {
                    // CSI: parameters then a final byte.
                    let mut j = i + 2;
                    while j < bytes.len() && !bytes[j].is_ascii_alphabetic() {
                        j += 1;
                    }
                    i = j + 1;
                    continue;
                }
                _ => {
                    out.push(' ');
                    i += 2;
                    continue;
                }
            }
        }
        if c.is_control() && c != '\n' {
            out.push(' ');
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// Extracts the latest device prompt from the cleaned output
/// (`parseDeviceCodePrompt`, deviceCode.ts:66): the last https URL on a
/// device-login path and a labeled one-time code near it.
pub fn parse_device_code_prompt(raw_output: &str) -> Option<DeviceCodePrompt> {
    if raw_output.is_empty() {
        return None;
    }
    let cleaned = clean_terminal_output(raw_output);
    // The last URL on a device/activate path.
    let mut url: Option<String> = None;
    let mut rest = cleaned.as_str();
    while let Some(pos) = rest.rfind("https://") {
        let tail = &rest[pos..];
        let end = tail.find(|c: char| c.is_whitespace()).unwrap_or(tail.len());
        let candidate = tail[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '"']);
        let lower = candidate.to_ascii_lowercase();
        if lower.contains("/device")
            || lower.contains("/devicelogin")
            || lower.contains("/activate")
            || lower.contains("/device-login")
            || lower.contains("/user-code")
        {
            url = Some(candidate.to_string());
            break;
        }
        rest = &rest[..pos];
    }
    url.as_ref()?;
    // The labeled code: "One-time code: XXXX-XXXX" (case-insensitive label
    // with optional "is"), or a bare XXXX-XXXX token.
    let code = labeled_code(&cleaned).or_else(|| bare_code(&cleaned))?;
    Some(DeviceCodePrompt { code, url: url? })
}

fn code_shape(token: &str) -> bool {
    // `ABCD-1234` style: two alphanumeric runs with a hyphen.
    let Some((left, right)) = token.split_once('-') else { return false };
    (4..=6).contains(&left.len())
        && (3..=6).contains(&right.len())
        && left.chars().all(|c| c.is_ascii_alphanumeric())
        && right.chars().all(|c| c.is_ascii_alphanumeric())
        && left.chars().any(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

fn labeled_code(cleaned: &str) -> Option<String> {
    let lower = cleaned.to_ascii_lowercase();
    let mut search = 0;
    while let Some(pos) = lower[search..].find("code") {
        let before = &lower[search..search + pos];
        let labeled = before.contains("one-time")
            || before.contains("device")
            || before.contains("verification")
            || before.contains("user")
            || before.trim_end().ends_with("enter");
        if labeled {
            let after = &cleaned[search + pos + 4..];
            let chars = after.char_indices();
            let mut scan = 0;
            for (idx, c) in chars {
                if c == ':' || c == ' ' {
                    scan = idx + c.len_utf8();
                } else {
                    break;
                }
            }
            let tail = &after[scan..];
            let end = tail.find(|c: char| !c.is_ascii_alphanumeric() && c != '-').unwrap_or(tail.len());
            let token = &tail[..end];
            if code_shape(token) {
                return Some(token.to_string());
            }
        }
        search += pos + 4;
        if search >= lower.len() {
            break;
        }
    }
    None
}

fn bare_code(cleaned: &str) -> Option<String> {
    for token in cleaned.split_whitespace() {
        let token = token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        if code_shape(token) {
            return Some(token.to_string());
        }
    }
    None
}

/// How the dialog tells the shell it is done. `Completed` fires once per
/// successful exit (exit code 0), like the TS `completedRef` guard.
#[derive(Clone, Debug, PartialEq)]
pub enum CliSignInEvent {
    /// The PTY exited 0: sign-in succeeded.
    Completed,
    /// Done, Cancel, Escape or Close: the shell kills the PTY if any.
    Closed,
}

const PANEL_WIDTH: f32 = 640.0;
const PANEL_HEIGHT: f32 = 380.0;
const TERMINAL_HEIGHT: f32 = 260.0;
const BUTTON_HEIGHT: f32 = 26.0;

/// The state of one sign-in attempt (`running` / exit-code, CliSignInDialog.tsx).
enum Phase {
    Running,
    Failed(String),
    Exited(i32),
}

pub struct CliSignInDialog {
    target: SignInTarget,
    /// The PTY's text, plain, newest last (the visible body).
    output: String,
    /// The rolling buffer the device parser reads.
    buffer: String,
    device: Option<DeviceCodePrompt>,
    copied: Option<String>,
    phase: Phase,
    focus_handle: FocusHandle,
}

impl EventEmitter<CliSignInEvent> for CliSignInDialog {}

impl CliSignInDialog {
    pub fn new(target: SignInTarget, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            target,
            output: String::new(),
            buffer: String::new(),
            device: None,
            copied: None,
            phase: Phase::Running,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Folds one host event (`onEvent`, CliSignInDialog.tsx:204): Output
    /// appends to the visible text and the parse buffer, Exited sets the
    /// phase and reports completion on code 0.
    pub fn apply_event(&mut self, event: &AgentLoginEvent, cx: &mut Context<Self>) {
        match event {
            AgentLoginEvent::Output { data } => {
                self.output.push_str(data);
                if self.output.len() > MAX_BUFFER_CHARS * 4 {
                    // Keep the visible tail bounded the same way.
                    let cut = self.output.len() - MAX_BUFFER_CHARS * 2;
                    let mut idx = cut;
                    while idx < self.output.len() && !self.output.is_char_boundary(idx) {
                        idx += 1;
                    }
                    self.output = self.output[idx..].to_string();
                }
                self.buffer = append_login_output(&self.buffer, data);
                let next = parse_device_code_prompt(&self.buffer);
                if next != self.device {
                    self.device = next;
                }
            }
            AgentLoginEvent::Exited { code } => {
                let code = code.unwrap_or(-1);
                if code == 0 {
                    self.phase = Phase::Exited(0);
                    cx.emit(CliSignInEvent::Completed);
                } else {
                    self.phase = Phase::Failed(code.to_string());
                }
            }
        }
        cx.notify();
    }

    /// A spawn failure the host reported (`setError`, CliSignInDialog.tsx:247).
    pub fn spawn_failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.phase = Phase::Failed(message);
        cx.notify();
    }

    pub fn is_running(&self) -> bool {
        matches!(self.phase, Phase::Running)
    }

    /// Focuses the terminal body so typed keys reach the PTY
    /// (`data-autofocus`, CliSignInDialog.tsx:364).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.focus_handle.clone();
        window.focus(&handle, cx);
    }

    fn copy_code(&mut self, cx: &mut Context<Self>) {
        if let Some(device) = self.device.clone() {
            cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(device.code.clone()));
            self.copied = Some(device.code);
            cx.notify();
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.is_running() {
            cx.stop_propagation();
            cx.emit(CliSignInEvent::Closed);
        }
    }

    fn button(
        &mut self,
        id: &'static str,
        label: &str,
        accent: bool,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static + Clone,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = tabbable(cx);
        let on_key = on_click.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .track_focus(&focus)
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(IslandsTheme::SPACING.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .when(accent, |s| s.bg(theme.accent()).text_color(theme.palette.fg_on_accent))
            .when(!accent, |s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
            .hover(|s| if accent { s.opacity(0.9) } else { s.bg(theme.palette.bg_stripe_hover) })
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on_click(this, window, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    on_key(this, window, cx);
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }
}

impl Render for CliSignInDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx("Sign In to {name}", &[("name", &self.target.title_key())]).to_string();
        let copied_label = tx.tx("Copied", &[]).to_string();
        let copy_label = tx.tx("Copy", &[]).to_string();
        let device_region_label = tx.tx("Device verification code", &[]).to_string();
        let code_label = tx.tx("One-time verification code", &[]).to_string();
        let done_label = tx.tx("Done", &[]).to_string();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let close_label = tx.tx("Close", &[]).to_string();
        let retry_label = tx.tx("Retry", &[]).to_string();
        let status_label = tx.tx("Complete sign-in in your browser or the terminal above…", &[]).to_string();
        // The error line, computed up front: `tx` must not outlive the
        // label hoists, the button builders below borrow `cx` mutably.
        let error_message = match &self.phase {
            Phase::Failed(message) => {
                Some(tx.tx("Sign-in exited with code {code}.", &[("code", message.as_str())]).to_string())
            }
            _ => None,
        };
        let running = self.is_running();
        let device_prompt = self.device.clone();
        let copied_code = self.copied.clone();
        let output_text = self.output.clone();

        let mut body = div().id("cli-signin-body").flex().flex_col().gap(px(spacing.two)).p(px(spacing.two));
        if running && let Some(device) = device_prompt.clone() {
            let copied = copied_code.as_deref() == Some(device.code.as_str());
            let copy_text = if copied { copied_label.clone() } else { copy_label.clone() };
            body = body.child(
                div()
                    .id("cli-signin-device")
                    .role(Role::Region)
                    .aria_label(device_region_label.clone())
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .p(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .bg(theme.palette.bg_stripe)
                    .child(
                        div().id("cli-signin-device-meta").flex().flex_col().gap(px(spacing.half)).child(
                            Label::new(code_label.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                    )
                    .child(
                        Label::new(device.code)
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(device.url)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(div().id("cli-signin-device-spacer").flex_1())
                    .child(self.button(
                        "cli-signin-copy-code",
                        &copy_text,
                        false,
                        |this, _, cx| {
                            this.copy_code(cx);
                        },
                        cx,
                    )),
            );
        }
        // The PTY's plain text, monospace, scrolled to the bottom.
        body = body.child(
            div()
                .id("cli-signin-terminal")
                .h(px(TERMINAL_HEIGHT))
                .overflow_y_scroll()
                .p(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .bg(theme.island())
                .border_1()
                .border_color(theme.hairline())
                .child(
                    Label::new(output_text)
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(theme.ink()),
                ),
        );
        match &self.phase {
            Phase::Running => {
                body = body.child(
                    div().id("cli-signin-status").child(
                        Label::new(status_label.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
                )
            }
            Phase::Failed(_) => {
                body = body.child(
                    div().id("cli-signin-error").role(Role::Alert).child(
                        Label::new(error_message.clone().unwrap_or_default())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.danger()),
                    ),
                )
            }
            Phase::Exited(0) => {}
            Phase::Exited(_) => {}
        }

        let footer = div()
            .id("cli-signin-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline());
        let footer = if running {
            footer
                .child(self.button(
                    "cli-signin-done",
                    &done_label,
                    false,
                    |_, _, cx| {
                        cx.emit(CliSignInEvent::Closed);
                    },
                    cx,
                ))
                .child(self.button(
                    "cli-signin-cancel",
                    &cancel_label,
                    true,
                    |_, _, cx| {
                        cx.emit(CliSignInEvent::Closed);
                    },
                    cx,
                ))
        } else {
            footer
                .child(self.button(
                    "cli-signin-close",
                    &close_label,
                    false,
                    |_, _, cx| {
                        cx.emit(CliSignInEvent::Closed);
                    },
                    cx,
                ))
                .child(self.button(
                    "cli-signin-retry",
                    &retry_label,
                    true,
                    |_, _, cx| {
                        // Retry re-spawns through the shell: the drain owns the
                        // host hop. Completed stays; the shell re-opens the dialog.
                        cx.emit(CliSignInEvent::Closed);
                    },
                    cx,
                ))
        };

        let panel = div()
            .id("cli-signin-panel")
            .w(px(PANEL_WIDTH))
            .h(px(PANEL_HEIGHT))
            .flex()
            .flex_col()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden()
            .shadow_lg()
            .child(
                div()
                    .id("cli-signin-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
            )
            .child(body)
            .child(footer);

        div()
            .id("cli-signin-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| this.handle_key(event, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::{DeviceCodePrompt, append_login_output, clean_terminal_output, parse_device_code_prompt};

    #[test]
    fn append_keeps_the_tail_bounded() {
        let base = "x".repeat(super::MAX_BUFFER_CHARS);
        let next = append_login_output(&base, "tail");
        assert!(next.len() <= super::MAX_BUFFER_CHARS + 8);
        assert!(next.ends_with("tail"));
    }

    #[test]
    fn clean_strips_sgr_and_osc() {
        let raw = "\x1b[1mbold\x1b[0m plain";
        assert_eq!(clean_terminal_output(raw).trim(), "bold plain");
    }

    #[test]
    fn parse_finds_labeled_code_and_device_url() {
        let raw = "First run the code.\n\x1b[1mOne-time code:\x1b[0m ABCD-1234\n\nOpen https://github.com/login/device and enter the code.";
        assert_eq!(
            parse_device_code_prompt(raw),
            Some(DeviceCodePrompt { code: "ABCD-1234".into(), url: "https://github.com/login/device".into() })
        );
    }

    #[test]
    fn parse_returns_none_without_device_url() {
        assert_eq!(parse_device_code_prompt("code ABCD-1234 nothing here"), None);
    }
}
