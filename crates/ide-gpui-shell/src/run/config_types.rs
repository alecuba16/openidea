//! Run configuration type table (slice 1 of the config editor,
//! EditConfigsDialog port): the declarative per-type form fields and the
//! `command_line` derivation, ported from `BUILTIN_TYPES`
//! (src/features/run/types.ts:606) — this slice ships the types the GPUI
//! fixtures exercise (shell, program, npm, node, bun, compound); the
//! remaining kinds stay on the board for slice 2.
//!
//! `params` (ide-run `RunExtras.params`) hold the type's own field values
//! and `command`/`args` derive from them (`withParams`, types.ts:702); the
//! table is pure data so the derivation is unit-testable without GPUI.

use std::collections::BTreeMap;

/// How a form field renders and validates
/// (workbench/contributions.ts:2127 `RunConfigTypeField`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldControl {
    Text,
    Textarea,
    Arguments,
    Select,
}

/// One declarative field of a type's form.
#[derive(Clone)]
pub struct TypeField {
    pub key: &'static str,
    pub label: &'static str,
    pub control: FieldControl,
    /// Select options: `(value, label)`.
    pub options: &'static [(&'static str, &'static str)],
    pub mono: bool,
    pub placeholder: &'static str,
    pub hint: &'static str,
    pub required: bool,
    /// `visible(params)`: the param key this field's visibility depends on
    /// and the value it must hold, or `None` for always visible.
    pub visible_when: Option<(&'static str, &'static str)>,
    /// An extra visibility guard: the field also needs this param key
    /// non-empty (shell's interpreter options, types.ts:73 `!!p.interpreter`).
    pub visible_non_empty: &'static str,
}

impl TypeField {
    /// A plain text field, the common shape.
    const fn text(key: &'static str, label: &'static str) -> Self {
        Self {
            key,
            label,
            control: FieldControl::Text,
            options: &[],
            mono: false,
            placeholder: "",
            hint: "",
            required: false,
            visible_when: None,
            visible_non_empty: "",
        }
    }

    const fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    const fn placeholder(mut self, placeholder: &'static str) -> Self {
        self.placeholder = placeholder;
        self
    }

    const fn visible(mut self, key: &'static str, value: &'static str) -> Self {
        self.visible_when = Some((key, value));
        self
    }

    /// Whether the field renders for `params` (`visible`, contributions.ts:2153).
    pub fn is_visible(&self, params: &BTreeMap<String, String>) -> bool {
        if !self.visible_non_empty.is_empty()
            && params.get(self.visible_non_empty).map(String::as_str).unwrap_or_default().trim().is_empty()
        {
            return false;
        }
        match self.visible_when {
            Some((key, value)) => params.get(key).map(String::as_str) == Some(value),
            None => true,
        }
    }

    const fn visible_non_empty(mut self, key: &'static str) -> Self {
        self.visible_non_empty = key;
        self
    }
}

/// The command line a type's params produce (`commandLine(params)`,
/// contributions.ts:2200): `command` + `args`, plus the working directory
/// when the type owns it (`ownsWorkingDirectory`, npm/bun).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandLine {
    pub command: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
}

impl CommandLine {
    fn new(command: impl Into<String>, args: Vec<String>) -> Self {
        Self { command: command.into(), args, cwd: None }
    }
}

/// A built-in configuration type (`RunConfigTypeContribution`, types.ts).
#[derive(Clone)]
pub struct ConfigType {
    pub id: &'static str,
    pub label: &'static str,
    pub fields: &'static [TypeField],
    /// Default `params` values (`defaults`).
    pub defaults: &'static [(&'static str, &'static str)],
    /// The label an unknown kind shows (`kindLabel`, configs.ts:201 — the
    /// kind itself, title-cased only when it has no label in the table).
    pub debug_only: bool,
    pub command_optional: bool,
    /// Whether the type's `command_line` produces anything at all; false
    /// for compound, whose members are ids not a command line.
    pub has_command_line: bool,
    /// `ownsWorkingDirectory`: `cwd` comes from a param, not `RunExtras`.
    pub owns_working_directory: bool,
}

impl ConfigType {
    const fn simple(id: &'static str, label: &'static str, fields: &'static [TypeField]) -> Self {
        Self {
            id,
            label,
            fields,
            defaults: &[],
            debug_only: false,
            command_optional: false,
            has_command_line: true,
            owns_working_directory: false,
        }
    }

    /// The type's default params (`newConfigDefaults`, types.ts:814).
    pub fn default_params(&self) -> BTreeMap<String, String> {
        self.defaults.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    /// The command line `params` produce; `None` when the type defines
    /// none (compound — `commandLine: () => null`, types.ts:538).
    pub fn command_line(&self, params: &BTreeMap<String, String>) -> Option<CommandLine> {
        if !self.has_command_line {
            return None;
        }
        let p = |key: &str| params.get(key).map(String::as_str).unwrap_or_default();
        let trimmed = |key: &str| p(key).trim();
        let args = |key: &str| parse_args(p(key));
        match self.id {
            // shell (types.ts:104-111): mode drives which fields build the line.
            "shell" => match p("mode") {
                "text" => Some(CommandLine::new(p("script").to_owned(), vec![])),
                "file" => {
                    let path = p("path").to_owned();
                    let interpreter = trimmed("interpreter");
                    let line = if interpreter.is_empty() {
                        CommandLine::new(path, args("options"))
                    } else {
                        let mut a = args("interpreterOptions");
                        a.push(path);
                        a.extend(args("options"));
                        CommandLine::new(interpreter, a)
                    };
                    Some(line)
                }
                _ => Some(CommandLine::new(p("command").to_owned(), args("args"))),
            },
            // program (types.ts:136)
            "program" => Some(CommandLine::new(p("program").to_owned(), args("arguments"))),
            // npm (types.ts:297-302)
            "npm" => {
                let command = {
                    let c = p("command");
                    if c.is_empty() { "run".to_owned() } else { c.to_owned() }
                };
                let mut a = vec![command.clone()];
                if command == "run" {
                    a.push(p("script").to_owned());
                }
                a.extend(args("arguments"));
                let executable = executable_of(p("packageManager"), p("executable"), "npm");
                let mut line = CommandLine::new(executable, a);
                line.cwd = non_empty(trimmed("packageDir"));
                Some(line)
            }
            // node (types.ts:374-376): nodeOptions and arguments are JVM-style
            // split args (splitJvmArgs, jvmTypes.ts:22 — plain parseArgs off-Windows).
            "node" => {
                let mut a = args("nodeOptions");
                let file = trimmed("file");
                if !file.is_empty() {
                    a.push(file.to_owned());
                }
                a.extend(args("arguments"));
                let interpreter = {
                    let i = trimmed("interpreter");
                    if i.is_empty() { "node".to_owned() } else { i.to_owned() }
                };
                Some(CommandLine::new(interpreter, a))
            }
            // bun (types.ts:411-416)
            "bun" => {
                let command = {
                    let c = p("command");
                    if c.is_empty() { "run".to_owned() } else { c.to_owned() }
                };
                let mut a = vec![command.clone()];
                if command == "run" {
                    a.push(p("script").to_owned());
                }
                a.extend(args("arguments"));
                let executable = executable_of(p("packageManager"), p("executable"), "bun");
                let mut line = CommandLine::new(executable, a);
                line.cwd = non_empty(trimmed("packageDir"));
                Some(line)
            }
            _ => None,
        }
    }
}

/// npm/bun's executable rule (types.ts:301): the package manager name,
/// unless `executable` names the same manager (then the full path).
fn executable_of(manager: &str, executable: &str, default: &str) -> String {
    let manager = if manager.is_empty() { default } else { manager };
    if !executable.is_empty() && command_name(executable) == manager {
        executable.to_owned()
    } else {
        manager.to_owned()
    }
}

/// The first path segment of a command (`commandName`, types.ts:28).
fn command_name(command: &str) -> String {
    let trimmed = command.trim();
    let path =
        trimmed.rsplit(['/', '\\']).next().map(|name| name.strip_suffix(".exe").unwrap_or(name)).unwrap_or(trimmed);
    path.to_owned()
}

fn non_empty(s: &str) -> Option<String> {
    if s.is_empty() { None } else { Some(s.to_owned()) }
}

/// `parseArgs` (commandLine.ts:35): splits argument text on whitespace,
/// honouring `'…'` and `"…"` quotes with backslash escapes. A dangling
/// quote keeps the quote open to end of input like the TS tokenizer (the
/// form validates separately; the editor never blocks on it).
pub fn parse_args(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut has = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if ch == '\\' && q == '"' {
                if let Some(&next) = chars.peek()
                    && matches!(next, '"' | '\\' | '$' | '`')
                {
                    current.push(next);
                    chars.next();
                    continue;
                }
                current.push(ch);
            } else {
                current.push(ch);
            }
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
            has = true;
        } else if ch == '\\' {
            if let Some(&next) = chars.peek() {
                current.push(next);
                chars.next();
                has = true;
            }
        } else if ch.is_whitespace() {
            if has || !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            has = false;
        } else {
            current.push(ch);
        }
    }
    if has || !current.is_empty() {
        out.push(current);
    }
    out
}

/// `formatArgs` (commandLine.ts:105): the inverse — quotes only when needed.
pub fn format_args(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if a.is_empty() {
                "''".to_owned()
            } else if a.chars().any(|c| matches!(c, ' ' | '\t' | '\'' | '"' | '\\' | '$' | '`')) {
                format!("'{}'", a.replace('\'', "'\\''"))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const SHELL_MODES: &[(&str, &str)] = &[("file", "Script file"), ("text", "Script text"), ("command", "Command line")];
const NPM_COMMANDS: &[(&str, &str)] = &[
    ("run", "run"),
    ("test", "test"),
    ("start", "start"),
    ("install", "install"),
    ("ci", "ci"),
    ("publish", "publish"),
    ("pack", "pack"),
];
const PACKAGE_MANAGERS: &[(&str, &str)] = &[("npm", "npm"), ("pnpm", "pnpm"), ("yarn", "yarn"), ("bun", "bun")];
const BUN_COMMANDS: &[(&str, &str)] = &[("run", "run"), ("test", "test")];

const SHELL_FIELDS: &[TypeField] = &[
    TypeField {
        key: "mode",
        label: "Execute",
        control: FieldControl::Select,
        options: SHELL_MODES,
        ..TypeField::text("mode", "Execute")
    },
    TypeField::text("path", "Script path").mono().required().visible("mode", "file"),
    TypeField::text("options", "Script options").mono().visible("mode", "file"),
    TypeField::text("interpreter", "Interpreter path")
        .mono()
        .placeholder("Run the script directly")
        .visible("mode", "file"),
    TypeField::text("interpreterOptions", "Interpreter options")
        .mono()
        .visible("mode", "file")
        .visible_non_empty("interpreter"),
    TypeField {
        key: "script",
        label: "Script text",
        control: FieldControl::Textarea,
        mono: true,
        required: true,
        ..TypeField::text("script", "Script text").visible("mode", "text")
    },
    TypeField::text("command", "Command")
        .mono()
        .required()
        .placeholder("e.g. ./gradlew or cargo")
        .visible("mode", "command"),
    TypeField {
        key: "args",
        label: "Arguments",
        control: FieldControl::Arguments,
        mono: true,
        placeholder: "Space separated; quote with ' or \"",
        ..TypeField::text("args", "Arguments").visible("mode", "command")
    },
];

const PROGRAM_FIELDS: &[TypeField] = &[
    TypeField::text("program", "Executable").mono().required().placeholder("Path or command on PATH"),
    TypeField {
        key: "arguments",
        label: "Program arguments",
        control: FieldControl::Arguments,
        mono: true,
        ..TypeField::text("arguments", "Program arguments")
    },
];

const NPM_FIELDS: &[TypeField] = &[
    TypeField::text("packageDir", "package.json directory").mono().placeholder("Project root"),
    TypeField {
        key: "command",
        label: "Command",
        control: FieldControl::Select,
        options: NPM_COMMANDS,
        ..TypeField::text("command", "Command")
    },
    TypeField::text("script", "Script").mono().required().visible("command", "run"),
    TypeField {
        key: "arguments",
        label: "Arguments",
        control: FieldControl::Arguments,
        mono: true,
        ..TypeField::text("arguments", "Arguments")
    },
    TypeField {
        key: "packageManager",
        label: "Package manager",
        control: FieldControl::Select,
        options: PACKAGE_MANAGERS,
        ..TypeField::text("packageManager", "Package manager")
    },
    TypeField::text("nodeInterpreter", "Node interpreter").mono().placeholder("Project default"),
];

const NODE_FIELDS: &[TypeField] = &[
    TypeField::text("interpreter", "Node interpreter").mono().placeholder("Project default"),
    TypeField::text("nodeOptions", "Node options").mono().placeholder("e.g. --env-file=.env --max-old-space-size=4096"),
    TypeField::text("file", "JavaScript file").mono().required(),
    TypeField {
        key: "arguments",
        label: "Application arguments",
        control: FieldControl::Arguments,
        mono: true,
        ..TypeField::text("arguments", "Application arguments")
    },
];

const BUN_FIELDS: &[TypeField] = &[
    TypeField::text("packageDir", "Working directory").mono().placeholder("Project root"),
    TypeField {
        key: "command",
        label: "Command",
        control: FieldControl::Select,
        options: BUN_COMMANDS,
        ..TypeField::text("command", "Command")
    },
    TypeField::text("script", "Script").mono().required().visible("command", "run"),
    TypeField {
        key: "arguments",
        label: "Arguments",
        control: FieldControl::Arguments,
        mono: true,
        ..TypeField::text("arguments", "Arguments")
    },
];

const COMPOUND_FIELDS: &[TypeField] = &[];

/// Slice 1's type table (`BUILTIN_TYPES`, types.ts:606): the kinds the
/// GPUI fixtures exercise. Slice 2 ports the rest from their *Types.ts
/// files; until then `type_for` falls back to the generic single-command
/// kind (the "Command" field every unlisted kind shows, ConfigForm:770).
pub const SLICE_ONE_TYPES: &[ConfigType] = &[
    ConfigType {
        id: "shell",
        label: "Shell Script",
        fields: SHELL_FIELDS,
        defaults: &[("mode", "file")],
        ..ConfigType::simple("shell", "Shell Script", SHELL_FIELDS)
    },
    ConfigType::simple("program", "Program", PROGRAM_FIELDS),
    ConfigType {
        id: "npm",
        label: "npm",
        fields: NPM_FIELDS,
        defaults: &[("packageManager", "npm"), ("command", "run")],
        owns_working_directory: true,
        ..ConfigType::simple("npm", "npm", NPM_FIELDS)
    },
    ConfigType::simple("node", "Node.js", NODE_FIELDS),
    ConfigType {
        id: "bun",
        label: "Bun",
        fields: BUN_FIELDS,
        defaults: &[("packageManager", "bun"), ("command", "run")],
        owns_working_directory: true,
        ..ConfigType::simple("bun", "Bun", BUN_FIELDS)
    },
    ConfigType {
        id: "compound",
        label: "Compound",
        fields: COMPOUND_FIELDS,
        has_command_line: false,
        debug_only: false,
        ..ConfigType::simple("compound", "Compound", COMPOUND_FIELDS)
    },
];

/// `typeFor(kind)` (types.ts:655).
pub fn type_for(kind: &str) -> Option<&'static ConfigType> {
    SLICE_ONE_TYPES.iter().find(|t| t.id == kind)
}

/// `kindLabel` (configs.ts:201): a registered type's label, else the kind
/// id itself title-cased (its first letter), as the tree groups show it.
pub fn kind_label(kind: &str) -> String {
    type_for(kind).map(|t| t.label.to_owned()).unwrap_or_else(|| {
        let mut chars = kind.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => kind.to_owned(),
        }
    })
}

/// `missingParams` (types.ts:756): the required field keys whose params
/// are blank, in field order — the form's highlighted-missing surface.
pub fn missing_params(kind: &str, params: &BTreeMap<String, String>) -> Vec<&'static str> {
    let Some(t) = type_for(kind) else { return Vec::new() };
    t.fields
        .iter()
        .filter(|f| {
            f.required
                && f.is_visible(params)
                && params.get(f.key).map(String::as_str).unwrap_or_default().trim().is_empty()
        })
        .map(|f| f.key)
        .collect()
}

/// `withParams` (types.ts:702) for the slice-1 types: writes `params` and
/// the command line they produce back onto the config; a type without a
/// command line (compound) keeps command/args empty. `cwd` is written only
/// for `owns_working_directory` kinds (npm/bun), the TS `cwd` field of the
/// returned line; other kinds keep the config's own `RunExtras` cwd.
pub fn with_params(config: &mut ide_run::RunConfig, params: BTreeMap<String, String>, kind: &str) {
    config.extras.params = params;
    if let Some(t) = type_for(kind)
        && let Some(line) = t.command_line(&config.extras.params)
    {
        config.command = line.command;
        config.args = line.args;
        if t.owns_working_directory {
            config.cwd = line.cwd.map(ide_core::IpcPath::from);
        }
    } else {
        config.command = String::new();
        config.args = Vec::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn parse_args_splits_on_whitespace_and_quotes() {
        assert_eq!(parse_args("a b c"), ["a", "b", "c"]);
        assert_eq!(parse_args("  a   b  "), ["a", "b"]);
        assert_eq!(parse_args("a 'b c' \"d e\""), ["a", "b c", "d e"]);
        assert_eq!(parse_args(r"a\ b"), ["a b"]);
        assert_eq!(parse_args(""), Vec::<String>::new());
        // Keep-syntax forms stay stable through a round trip.
        let round = format_args(&parse_args("x 'y z' \"w\""));
        assert_eq!(parse_args(&round), ["x", "y z", "w"]);
    }

    #[test]
    fn format_args_quotes_only_when_needed() {
        assert_eq!(format_args(&["a".into(), "b c".into(), "".into()]), "a 'b c' ''");
        assert_eq!(format_args(&["it's".into()]), "'it'\\''s'");
    }

    #[test]
    fn shell_command_line_per_mode() {
        let shell = type_for("shell").unwrap();
        // file mode: the script runs directly.
        let p = params(&[("mode", "file"), ("path", "scripts/deploy.sh"), ("options", "-v --x=1")]);
        let line = shell.command_line(&p).unwrap();
        assert_eq!(line.command, "scripts/deploy.sh");
        assert_eq!(line.args, ["-v", "--x=1"]);
        // file mode with an interpreter: interpreter + options + path + options.
        let p = params(&[
            ("mode", "file"),
            ("path", "app.sh"),
            ("interpreter", "/bin/bash"),
            ("interpreterOptions", "-e"),
            ("options", "one 'two three'"),
        ]);
        let line = shell.command_line(&p).unwrap();
        assert_eq!(line.command, "/bin/bash");
        assert_eq!(line.args, ["-e", "app.sh", "one", "two three"]);
        // text mode: the script text is the command.
        let p = params(&[("mode", "text"), ("script", "echo hi")]);
        let line = shell.command_line(&p).unwrap();
        assert_eq!(line.command, "echo hi");
        assert!(line.args.is_empty());
        // command mode: command + parsed args.
        let p = params(&[("mode", "command"), ("command", "cargo"), ("args", "build --release")]);
        let line = shell.command_line(&p).unwrap();
        assert_eq!(line.command, "cargo");
        assert_eq!(line.args, ["build", "--release"]);
    }

    #[test]
    fn program_command_line() {
        let t = type_for("program").unwrap();
        let line = t.command_line(&params(&[("program", "./tool"), ("arguments", "-n 3")])).unwrap();
        assert_eq!(line.command, "./tool");
        assert_eq!(line.args, ["-n", "3"]);
    }

    #[test]
    fn npm_command_line_defaults_and_executable() {
        let npm = type_for("npm").unwrap();
        assert_eq!(npm.default_params().get("command").map(String::as_str), Some("run"));
        let line = npm
            .command_line(&params(&[
                ("command", "run"),
                ("script", "dev"),
                ("arguments", "--watch"),
                ("packageDir", "web"),
            ]))
            .unwrap();
        assert_eq!(line.command, "npm");
        assert_eq!(line.args, ["run", "dev", "--watch"]);
        assert_eq!(line.cwd.as_deref(), Some("web"));
        // A pnpm executable path wins over the bare manager name.
        let line = npm
            .command_line(&params(&[
                ("packageManager", "pnpm"),
                ("command", "install"),
                ("executable", "/usr/local/bin/pnpm"),
            ]))
            .unwrap();
        assert_eq!(line.command, "/usr/local/bin/pnpm");
        assert_eq!(line.args, ["install"]);
        // An executable naming another manager is ignored.
        let line = npm.command_line(&params(&[("packageManager", "npm"), ("executable", "/bin/yarn")])).unwrap();
        assert_eq!(line.command, "npm");
    }

    #[test]
    fn node_command_line_splits_options() {
        let node = type_for("node").unwrap();
        let line = node
            .command_line(&params(&[
                ("interpreter", "tsx"),
                ("nodeOptions", "--env-file=.env"),
                ("file", "src/main.ts"),
                ("arguments", "a b"),
            ]))
            .unwrap();
        assert_eq!(line.command, "tsx");
        assert_eq!(line.args, ["--env-file=.env", "src/main.ts", "a", "b"]);
        // Empty interpreter falls back to plain node.
        let line = node.command_line(&params(&[("file", "x.js")])).unwrap();
        assert_eq!(line.command, "node");
    }

    #[test]
    fn bun_command_line() {
        let bun = type_for("bun").unwrap();
        let line =
            bun.command_line(&params(&[("command", "run"), ("script", "start"), ("packageDir", "app")])).unwrap();
        assert_eq!(line.command, "bun");
        assert_eq!(line.args, ["run", "start"]);
        assert_eq!(line.cwd.as_deref(), Some("app"));
    }

    #[test]
    fn compound_has_no_command_line() {
        let t = type_for("compound").unwrap();
        assert!(t.command_line(&BTreeMap::new()).is_none());
    }

    #[test]
    fn missing_params_lists_required_blanks_in_order() {
        let npm = "npm";
        let p = params(&[("command", "install")]);
        // script is required but only visible when command == run.
        assert!(missing_params(npm, &p).is_empty());
        let p = params(&[("command", "run"), ("script", "  ")]);
        assert_eq!(missing_params(npm, &p), ["script"]);
    }

    #[test]
    fn with_params_writes_command_and_cwd() {
        let mut config = ide_run::RunConfig {
            id: "user:x".into(),
            name: "x".into(),
            kind: "npm".into(),
            command: String::new(),
            args: vec![],
            cwd: None,
            env: BTreeMap::new(),
            detected: false,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        };
        with_params(&mut config, params(&[("command", "run"), ("script", "dev"), ("packageDir", "web")]), "npm");
        assert_eq!(config.command, "npm");
        assert_eq!(config.args, ["run", "dev"]);
        assert_eq!(config.cwd.as_ref().map(|p| p.to_string_lossy().to_string()).as_deref(), Some("web"));

        config.kind = "compound".into();
        with_params(&mut config, BTreeMap::new(), "compound");
        assert_eq!(config.command, "");
        assert!(config.args.is_empty());
    }

    #[test]
    fn kind_label_uses_table_or_title_case() {
        assert_eq!(kind_label("npm"), "npm");
        assert_eq!(kind_label("compound"), "Compound");
        assert_eq!(kind_label("cargo"), "Cargo");
        assert_eq!(kind_label("go-test"), "Go-test");
    }
}
