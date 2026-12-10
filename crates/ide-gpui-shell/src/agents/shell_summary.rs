//! Reading what an agent's shell command does, from its text alone
//! (shellSummary.ts, plus the `cd`/preview helpers of shellCommand.ts
//! and session/shared.ts's commandTitle chain).
//!
//! TS parses with `unbash` and walks the AST's statements; this port
//! keeps the same statement granularity without an AST: statements are
//! `;`/newline-separated, a `for … done` loop and a trailing-`&&`
//! continuation stay whole by merging their pieces, and `&&` chains
//! stay one statement like unbash's `AndOr` (which `actionFor` leaves
//! unsummarized). A `cmd | head/tail` pipeline passes through to its
//! first command, like `pipelineInput`.

use ide_gpui::platform::i18n::TextCatalogs;

/// One recognized step (TS `Action`): its resolved catalog label (any
/// `{count}` already substituted, like TS's immediate `.replace`) and
/// the path it names, if any.
struct Action {
    label: String,
    target: Option<String>,
}

/// One statement of the script: its raw text (trimmed), whether it ran
/// in the background.
struct Step {
    raw: String,
    background: bool,
}

/// Byte offsets of each `split_args` word in `raw`, searched in order;
/// words carry their quotes, so each appears literally in the text.
fn word_offsets(raw: &str, words: &[String]) -> Vec<usize> {
    let mut offsets = Vec::with_capacity(words.len());
    let mut at = 0;
    for word in words {
        let Some(found) = raw.get(at..).and_then(|rest| rest.find(word.as_str())) else {
            // A word the splitter normalized (quotes dropped, `$var`
            // spelling) no longer appears literally: keep the running
            // offset, the caller only needs `do`/`done`'s positions.
            offsets.push(at);
            continue;
        };
        at += found;
        offsets.push(at);
        at += word.len();
    }
    offsets
}

/// Statement split (unbash's `ast.commands`): `;`/newline-separated
/// pieces, with a `for … done` loop's and a trailing-`&&` continuation's
/// pieces merged back together.
fn steps(script: &str) -> Vec<Step> {
    let mut out = Vec::new();
    let mut pending: Option<String> = None;
    for piece in script.split([';', '\n']) {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        let merged = match pending.take() {
            Some(head) => format!("{head}; {piece}"),
            None => piece.to_owned(),
        };
        let incomplete = !merged.contains("done")
            && (merged.split_whitespace().next() == Some("for") || merged.trim_end().ends_with("&&"));
        if incomplete {
            pending = Some(merged);
        } else {
            let background = merged.trim_end().ends_with('&') && !merged.trim_end().ends_with("&&");
            let raw = merged.trim_end().trim_end_matches('&').trim_end().to_owned();
            out.push(Step { raw, background });
        }
    }
    out
}

/// `loopTargets` (shellSummary.ts:27-40): the loop's words, brace pairs
/// `{a,b}` expanded, substitutions rejected, `first +N` when several.
fn loop_targets(words: &[String]) -> Option<String> {
    let in_at = words.iter().position(|w| w == "in")?;
    let do_at = words.iter().position(|w| w == "do")?;
    if do_at < in_at || words.last()? != "done" {
        return None;
    }
    let mut paths: Vec<String> = Vec::new();
    for word in &words[in_at + 1..do_at] {
        // `prefix{a,b}suffix` expands to the brace's alternatives.
        if let Some(open) = word.find('{')
            && let Some(close) = word.rfind('}')
            && open < close
        {
            let (prefix, rest) = word.split_at(open);
            let inner = &rest[1..close - open - 1];
            let suffix = &word[close + 1..];
            let names: Vec<&str> = inner.split(',').collect();
            if names.len() > 1
                && prefix.chars().all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
                && suffix.chars().all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
                && names
                    .iter()
                    .all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)))
            {
                paths.extend(names.iter().map(|n| format!("{prefix}{n}{suffix}")));
                continue;
            }
        }
        // Literal words only: substitutions (`$`, backticks) opt out,
        // a plain double-quoted word without them still counts. A `;`
        // or `&` the splitter left attached to the word is a separator,
        // not part of the path.
        let bare = word.trim_matches('"').trim_end_matches([';', '&']);
        if bare.contains(['$', '`', '(', '<', '>']) {
            return None;
        }
        paths.push(bare.to_owned());
    }
    if paths.is_empty() {
        None
    } else {
        Some(paths[0].clone() + &if paths.len() > 1 { format!(" +{}", paths.len() - 1) } else { String::new() })
    }
}

/// `printsHeading` (shellSummary.ts:44-55): a display-only `echo`/`printf`
/// header inside a loop body, skipped when naming the loop's work.
fn prints_heading(words: &[String]) -> bool {
    match words.first().map(String::as_str) {
        Some("echo") | Some("printf") => {
            words[1..].iter().all(|w| !w.starts_with('-') && !w.contains(['(', ')', '<', '>']) && !w.contains("${"))
        }
        _ => false,
    }
}

/// `pipelineInput` (shellSummary.ts:57-69): a plain command, or a
/// pipeline whose later parts are only `head`/`tail` (optionally `-N` /
/// `-n N`); the first command is the one inspected.
fn pipeline_input(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.split('|').collect();
    let head = parts.first()?.trim().to_owned();
    for part in &parts[1..] {
        let words = ide_run::import::split_args(part);
        let ok = words.first().is_some_and(|w| w == "head" || w == "tail")
            && words[1..].iter().all(|w| {
                w == "-n" || w.strip_prefix('-').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            });
        if !ok {
            return None;
        }
    }
    Some(head)
}

/// `fileCommand` (shellSummary.ts:14-25): `git status [--short|-s]`,
/// `ls [-alh] [path]`, `cat [--] path`, the `sed -n 'Np'` excerpt.
/// A pathless `ls` names the current folder.
fn file_command(raw: &str, tx: &TextCatalogs) -> Option<Action> {
    let words = ide_run::import::split_args(raw);
    let unquote = |w: &str| w.trim_matches(['"', '\'']).to_owned();
    let path_ok = |w: &str| {
        !w.is_empty()
            && (w.chars().all(|c| c.is_ascii_alphanumeric() || "._/~+-".contains(c))
                || (w.starts_with('\'') && w.ends_with('\'') && w.len() > 2 && !w[1..w.len() - 1].contains('\''))
                || (w.starts_with('"')
                    && w.ends_with('"')
                    && w.len() > 2
                    && !w[1..w.len() - 1].contains(['"', '$', '`'])))
    };
    match words.first().map(String::as_str) {
        Some("git") if words.len() == 2 && words[1] == "status" => {
            Some(Action { label: tx.tx("Check Git status", &[]), target: None })
        }
        Some("git") if words.len() == 3 && words[1] == "status" && (words[2] == "--short" || words[2] == "-s") => {
            Some(Action { label: tx.tx("Check Git status", &[]), target: None })
        }
        Some("ls") => {
            let flags = words[1..].iter().take_while(|w| w.starts_with('-')).count();
            if !words[1..1 + flags].iter().all(|w| w.len() > 1 && w[1..].chars().all(|c| "alh".contains(c))) {
                return None;
            }
            let rest = &words[1 + flags..];
            let target = match rest.first() {
                Some(p) if rest.len() == 1 && path_ok(p) => unquote(p).to_owned(),
                None => tx.tx("current folder", &[]),
                _ => return None,
            };
            Some(Action { label: tx.tx("List {paths}", &[]), target: Some(target) })
        }
        Some("cat") => {
            let path = if words.get(1).is_some_and(|w| w == "--") { words.get(2) } else { words.get(1) }?;
            if !path_ok(path) {
                return None;
            }
            Some(Action { label: tx.tx("Read {paths}", &[]), target: Some(unquote(path).to_owned()) })
        }
        Some("sed") if words.len() == 4 && words[1] == "-n" && words[2].ends_with('p') => {
            let addr = &words[2][..words[2].len() - 1];
            let addr_ok =
                addr.chars().all(|c| c.is_ascii_digit()) || addr == "$" || (addr.starts_with('/') && addr.len() > 1);
            if !addr_ok || !path_ok(&words[3]) {
                return None;
            }
            Some(Action { label: tx.tx("Read {paths}", &[]), target: Some(unquote(&words[3]).to_owned()) })
        }
        _ => None,
    }
}

/// `loopAction` (shellSummary.ts:71-87): the loop body's one command
/// (headers skipped, pipelines like `pipelineInput`), which must end
/// with the loop variable.
fn loop_action(raw: &str, tx: &TextCatalogs) -> Option<Action> {
    let words = ide_run::import::split_args(raw);
    let target = loop_targets(&words)?;
    let do_at = words.iter().position(|w| w == "do")?;
    let done_at = words.iter().position(|w| w == "done")?;
    if done_at < do_at {
        return None;
    }
    let body = &words[do_at + 1..done_at];
    // A background command in the body opts the whole loop out (the TS
    // `step.background` check).
    if body.iter().any(|w| w == "&") {
        return None;
    }
    let offsets = word_offsets(raw, &words);
    let body_text = &raw[offsets[do_at] + 2..offsets[done_at]];
    let mut work: Vec<&str> = body_text
        .split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && !prints_heading(&ide_run::import::split_args(s)))
        .collect();
    if work.len() != 1 {
        return None;
    }
    let command = pipeline_input(work[0])?;
    let cmd_words = ide_run::import::split_args(&command);
    // No `VAR=value` prefix and no redirections (the TS `prefix`/`redirects`).
    if cmd_words.iter().take(cmd_words.len() - 1).any(|w| w.contains('=') || w.contains(['>', '<'])) {
        return None;
    }
    let var = words.get(1)?;
    // The loop variable in any of its four spellings (shared.ts:79-80's
    // list); `split_args` drops quotes, so search the raw command text.
    let forms = [format!("\"${var}\""), format!("\"${{{var}}}\""), format!("${var}"), format!("${{{var}}}")];
    // The variable's last occurrence ends the command: the spelling
    // that reaches furthest is the complete final word (the quoted
    // `"$f"` over the bare `$f` inside it), and the operation is the
    // text before that word (TS's `file.pos`).
    let operation = forms
        .iter()
        .filter_map(|form| command.rfind(form.as_str()).map(|at| (at + form.len(), command[..at].trim_end())))
        .max_by_key(|(end, _)| *end)
        .map(|(_, op)| op)?;
    if operation == "cat" {
        return Some(Action { label: tx.tx("Read {paths}", &[]), target: Some(target) });
    }
    if operation == "wc -l" {
        return Some(Action { label: tx.tx("Count lines in {paths}", &[]), target: Some(target) });
    }
    if let Some(rest) = operation.strip_prefix("grep") {
        // `grep [-E] 'pattern'` (the TS regex, shellSummary.ts:84).
        let rest = rest.trim().strip_prefix("-E").unwrap_or(rest.trim()).trim();
        if rest.starts_with('\'') && rest.ends_with('\'') && rest.len() > 2 {
            return Some(Action { label: tx.tx("Search {paths}", &[]), target: Some(target) });
        }
        return None;
    }
    if let Some(rest) = operation.strip_prefix("head") {
        let rest = rest.trim();
        let count = if rest.is_empty() {
            "10".to_owned()
        } else if let Some(n) = rest.strip_prefix("-n") {
            n.trim().to_owned()
        } else if let Some(n) = rest.strip_prefix('-') {
            n.to_owned()
        } else {
            return None;
        };
        if !count.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let label = tx.tx("Read first {count} lines of {paths}", &[]).replace("{count}", &count);
        return Some(Action { label, target: Some(target) });
    }
    None
}

/// `programNames` (shellSummary.ts:96-110): the command names a long
/// unknown statement still names the first word of each command, over
/// `&&` segments and pipeline parts.
fn program_names(raw: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for segment in raw.split("&&") {
        for part in segment.split('|') {
            if let Some(name) = ide_run::import::split_args(part).into_iter().next()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || "._/+-".contains(c))
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
    }
    names
}

/// `splitLeadingCd` (shellCommand.ts:7): a leading `cd <dir> &&` (or `;`),
/// the directory quoted or bare. `None` when the command is the `cd` alone.
pub fn split_leading_cd(command: &str) -> (String, Option<String>) {
    let trimmed = command.trim_start();
    let Some(rest) = trimmed.strip_prefix("cd ") else { return (command.to_owned(), None) };
    let rest = rest.trim_start();
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'');
    let (dir, after) = match quote {
        Some(q) => {
            let inner = &rest[1..];
            let Some(end) = inner.find(q) else { return (command.to_owned(), None) };
            (&rest[..2 + end], &rest[2 + end + 1..])
        }
        None => match rest.find(char::is_whitespace) {
            Some(end) => (&rest[..end], &rest[end..]),
            None => return (command.to_owned(), None),
        },
    };
    let after = after.trim_start();
    let Some(after) = after.strip_prefix("&&").or_else(|| after.strip_prefix(';')) else {
        return (command.to_owned(), None);
    };
    let command = after.trim_start();
    if command.is_empty() {
        return (command.to_owned(), None);
    }
    let dir = dir.trim_matches(|c| c == '"' || c == '\'').trim_end_matches('/').to_owned();
    (command.to_owned(), Some(dir))
}

/// `commandProgram` (shellCommand.ts:24-34): the program a shell command
/// runs, past leading `cd` and `VAR=` setup, its basename only; shell
/// keywords and odd names stay `None`.
pub fn command_program(command: &str) -> Option<String> {
    let mut rest = command.trim_start();
    let mut after_cd_buf = String::new();
    loop {
        let (after_cd, dir) = split_leading_cd(rest);
        if dir.is_some() {
            after_cd_buf = after_cd;
            rest = after_cd_buf.trim_start();
            continue;
        }
        match strip_assignment(rest) {
            Some(next) => rest = next,
            None => break,
        }
    }
    let word = first_word(rest)?;
    const KEYWORDS: [&str; 18] = [
        "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "in", "function",
        "export", "unset", "source", "cd",
    ];
    if KEYWORDS.contains(&word.as_str()) {
        return None;
    }
    let program = word.rsplit(['/', '\\']).next().unwrap_or(&word);
    let mut chars = program.chars();
    let valid = chars.next().is_some_and(|c| c.is_alphanumeric() || c == '_')
        && program.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '+' || c == '-');
    valid.then(|| program.to_owned())
}

/// A leading `VAR=value` assignment, shellCommand.ts:25-29's
/// `assignmentPrefix` (value optional).
fn strip_assignment(rest: &str) -> Option<&str> {
    let bytes = rest.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            let quote = bytes.get(i).filter(|b| **b == b'"' || **b == b'\'');
            match quote {
                Some(_) => {
                    let q = bytes[i];
                    i += 1;
                    while i < bytes.len() && bytes[i] != q {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                }
                None => {
                    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                }
            }
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            return Some(&rest[i..]);
        }
    }
    None
}

/// The first word, quotes stripped (shellCommand.ts:31's `firstWord`).
fn first_word(rest: &str) -> Option<String> {
    let rest = rest.trim_start();
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    let mut word = &rest[..end];
    if word.len() > 1 {
        let first = word.as_bytes()[0];
        let last = word.as_bytes()[word.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            word = &word[1..word.len() - 1];
        }
    }
    (!word.is_empty()).then(|| word.to_owned())
}

/// `folderPrefix` (shared.ts:44-52): the task's own folder dropped from
/// titles; on Windows either separator and any letter case.
pub fn short_title(task_cwd: Option<&str>, title: &str) -> String {
    let Some(cwd) = task_cwd.map(|c| c.trim_end_matches(['/', '\\'])) else { return title.to_owned() };
    if cwd.is_empty() {
        return title.to_owned();
    }
    let windows = cwd.contains('\\') || cwd.len() > 1 && cwd.as_bytes()[1] == b':';
    let lower = if windows { title.to_lowercase() } else { title.to_owned() };
    let mut at = 0;
    while let Some(found) = lower[at..].find(cwd) {
        let hit = at + found;
        let after = hit + cwd.len();
        let sep_ok = lower[after..].chars().next().is_some_and(|c| c == '/' || windows && c == '\\');
        if sep_ok {
            let mut out = title[..hit].to_owned();
            out.push_str(&title[after + 1..]);
            return out;
        }
        at = hit + 1;
    }
    title.to_owned()
}

/// `commandPreview` (shellCommand.ts:60): skip standalone setup lines
/// (`cd <dir>` / `VAR=value` alone on their line) before a script.
pub fn command_preview(command: &str) -> String {
    let script = command.trim();
    let mut rest = script;
    loop {
        let line = rest.lines().next().unwrap_or("");
        let t = line.trim_end();
        let after = &rest[line.len()..];
        let is_setup = {
            let t = t.trim();
            (t.starts_with("cd ") && !t.contains("&&") && t[3..].trim().split_whitespace().count() == 1)
                || t.split_once('=').is_some_and(|(k, v)| {
                    !k.is_empty()
                        && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                        && v.split_whitespace().count() <= 1
                })
        };
        if is_setup && !after.trim_start().is_empty() {
            rest = after.trim_start_matches(['\r', '\n']);
        } else {
            break;
        }
    }
    if rest.is_empty() { script.to_owned() } else { rest.to_owned() }
}

/// `sameFolder` (shared.ts:59-62): the same folder under either
/// separator on Windows, any letter case, trailing separators dropped.
fn same_folder(a: &str, b: &str) -> bool {
    let windows = |p: &str| p.contains('\\') || p.len() > 1 && p.as_bytes()[1] == b':';
    let norm = |p: &str| {
        let p = p.trim_end_matches(['/', '\\']);
        if windows(p) { p.replace('\\', "/").to_lowercase() } else { p.to_owned() }
    };
    norm(a) == norm(b)
}

/// `commandTitle` (shared.ts:73-82): the command without the `cd <dir> &&`
/// agents put before every call (the task's own folder dropped, the
/// summary applied), and the folder it moved to when that is not the
/// task's own, since the command is what tells calls apart.
pub fn command_title(
    task_cwd: Option<&str>,
    title: Option<&str>,
    fallback: &str,
    tx: &TextCatalogs,
) -> (String, Option<String>) {
    let Some(title) = title else {
        return (short_title(task_cwd, fallback), None);
    };
    let (command, dir) = split_leading_cd(title);
    let preview = command_preview(&short_title(task_cwd, &command));
    let dir = dir.filter(|d| d != "." && task_cwd.is_some_and(|cwd| !same_folder(d, cwd)));
    (shell_summary(&preview, tx).unwrap_or(preview), dir)
}

/// `shellSummary` (shellSummary.ts:112-139): up to three ` · `-joined
/// clauses naming what a multi-step shell command does. `None` for a
/// single statement (the TS `[;&|\n]` gate) or an unrecognizable short
/// script; a too-long script is `Shell script`, and long unknown
/// statements name their programs.
pub fn shell_summary(script: &str, tx: &TextCatalogs) -> Option<String> {
    if !script.contains([';', '&', '|', '\n']) {
        return None;
    }
    if script.len() > 16_384 {
        return Some(tx.tx("Shell script", &[]));
    }
    let long = script.len() > 80;
    // Groups of same-label steps (the TS `groups` array): each keeps its
    // targets; the join takes two, the rest ellipsizes as `+N`.
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for step in steps(script) {
        let action = if step.background {
            None
        } else if step.raw.split_whitespace().next() == Some("for") {
            loop_action(&step.raw, tx)
        } else {
            pipeline_input(&step.raw).and_then(|head| file_command(&head, tx))
        };
        let action = match action {
            Some(action) => action,
            None => {
                if !long {
                    return None;
                }
                // Unknown long steps still name their programs (TS programNames).
                let names = program_names(&step.raw);
                let preview = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
                    + if names.len() > 3 { " …" } else { "" };
                Action {
                    label: if preview.is_empty() {
                        tx.tx("Shell script", &[])
                    } else {
                        tx.tx("Run {name}", &[("name", preview.as_str())])
                    },
                    target: None,
                }
            }
        };
        if groups.last().map(|(l, _)| *l != action.label).unwrap_or(true) {
            groups.push((action.label, Vec::new()));
        }
        if let Some(target) = action.target {
            groups.last_mut().unwrap().1.push(target);
        }
    }
    let mut labels: Vec<String> = Vec::new();
    for (label, targets) in groups.iter().take(3) {
        let preview = targets.iter().take(2).cloned().collect::<Vec<_>>().join(", ")
            + &if targets.len() > 2 { format!(" +{}", targets.len() - 2) } else { String::new() };
        labels.push(label.replace("{paths}", &preview));
    }
    if groups.len() > 3 {
        labels.push("…".to_owned());
    }
    let joined = labels.join(" · ");
    (!joined.is_empty()).then_some(joined)
}

/// `formatDuration` (conversation.ts:173): the Elapsed label's shape,
/// `450 ms` under a second, then `12s`, `3m 05s`, `2h 07m`.
pub fn format_duration(ms: f64) -> String {
    let total = ms.max(0.0).round() as u64;
    if total < 1000 {
        return format!("{total}ms");
    }
    let s = total / 1000;
    if s < 60 {
        return format!("{s}s");
    }
    let m = s / 60;
    if m < 60 {
        return format!("{m}m {:02}s", s % 60);
    }
    format!("{}h {:02}m", m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx() -> TextCatalogs {
        // The English source text is the key itself, so an empty catalog's
        // tx() answers exactly the key (with params filled).
        TextCatalogs::for_tests()
    }

    #[test]
    fn split_leading_cd_strips_the_prefix() {
        let (command, dir) = split_leading_cd("cd /project && cargo test");
        assert_eq!(command, "cargo test");
        assert_eq!(dir.as_deref(), Some("/project"));
        let (command, dir) = split_leading_cd("cd 'a b' && ls");
        assert_eq!(command, "ls");
        assert_eq!(dir.as_deref(), Some("a b"));
        let (command, dir) = split_leading_cd("cargo test");
        assert_eq!(command, "cargo test");
        assert!(dir.is_none());
    }

    #[test]
    fn command_program_names_the_program() {
        // shellCommand.ts:24-34's cases: setup stripped, basename
        // taken, keywords rejected.
        assert_eq!(command_program("cargo test").as_deref(), Some("cargo"));
        assert_eq!(command_program("cd /proj && pnpm build").as_deref(), Some("pnpm"));
        assert_eq!(command_program("FOO=1 ./scripts/x.sh").as_deref(), Some("x.sh"));
        assert_eq!(command_program("/usr/local/bin/node -v").as_deref(), Some("node"));
        assert_eq!(command_program("'my tool' --flag").as_deref(), None);
        assert_eq!(command_program("if true; then").as_deref(), None);
        assert_eq!(command_program("cd somewhere").as_deref(), None);
        assert_eq!(command_program("").as_deref(), None);
    }

    #[test]
    fn short_title_drops_the_task_folder() {
        assert_eq!(short_title(Some("/proj"), "cat /proj/src/main.rs"), "cat src/main.rs");
        assert_eq!(short_title(None, "cat /proj/src/main.rs"), "cat /proj/src/main.rs");
    }

    #[test]
    fn command_preview_skips_setup_lines() {
        assert_eq!(command_preview("cd /proj\ncargo test"), "cargo test");
        assert_eq!(command_preview("A=1\nmake"), "make");
        assert_eq!(command_preview("cargo test"), "cargo test");
    }

    #[test]
    fn single_statement_has_no_summary() {
        assert!(shell_summary("cargo test", &tx()).is_none());
    }

    #[test]
    fn semicolon_steps_group_into_clauses() {
        let summary = shell_summary("ls src; git status", &tx()).unwrap();
        assert_eq!(summary, "List src · Check Git status");
        let summary = shell_summary("cat README.md; cat Cargo.toml", &tx()).unwrap();
        assert_eq!(summary, "Read README.md, Cargo.toml");
        let summary = shell_summary("ls; ls src; ls test", &tx()).unwrap();
        assert_eq!(summary, "List current folder, src +1");
    }

    #[test]
    fn and_or_chain_is_one_statement() {
        // `&&` is one AndOr statement in TS: short and unrecognized.
        assert!(shell_summary("ls src && git status", &tx()).is_none());
        // Long: the programs are named instead.
        let script =
            "cargo build --release --target x86_64-unknown-linux-musl && cargo test --workspace --all-features";
        assert_eq!(shell_summary(script, &tx()).unwrap(), "Run cargo");
    }

    #[test]
    fn pipeline_into_head_reads_the_file() {
        let summary = shell_summary("cat a.txt | head; cat b.txt | head -5", &tx()).unwrap();
        assert_eq!(summary, "Read a.txt, b.txt");
    }

    #[test]
    fn for_loop_over_files_counts_lines() {
        let summary = shell_summary("for f in a.txt b.txt c.txt; do wc -l \"$f\"; done", &tx()).unwrap();
        assert_eq!(summary, "Count lines in a.txt +2");
    }

    #[test]
    fn for_loop_reads_first_lines_and_skips_headers() {
        let summary = shell_summary("for f in *.log; do echo \"== $f\"; head -n 20 \"$f\"; done", &tx()).unwrap();
        assert_eq!(summary, "Read first 20 lines of *.log");
    }

    #[test]
    fn for_loop_searches_with_grep() {
        let summary = shell_summary("for f in src/*.rs; do grep 'TODO' \"$f\"; done", &tx()).unwrap();
        assert_eq!(summary, "Search src/*.rs");
    }

    #[test]
    fn unknown_long_step_names_programs() {
        let script = "docker build --platform linux/amd64 -t openidea:test .; terraform apply -auto-approve -var image=openidea:test; cargo publish --dry-run --allow-dirty";
        assert_eq!(shell_summary(script, &tx()).unwrap(), "Run docker · Run terraform · Run cargo");
    }

    #[test]
    fn background_steps_are_not_summarized() {
        assert!(shell_summary("ls src &", &tx()).is_none());
    }

    #[test]
    fn command_title_applies_the_summary() {
        let (title, dir) = command_title(Some("/proj"), Some("cd /proj && ls src; git status"), "", &tx());
        assert_eq!(title, "List src · Check Git status");
        assert!(dir.is_none());
        let (title, dir) = command_title(Some("/proj"), Some("cd /other && ls src"), "", &tx());
        assert_eq!(dir.as_deref(), Some("/other"));
        let (title, dir) = command_title(Some("/proj"), None, "cd /proj && cargo test", &tx());
        assert_eq!(title, "cd /proj && cargo test");
        assert!(dir.is_none());
    }
}
