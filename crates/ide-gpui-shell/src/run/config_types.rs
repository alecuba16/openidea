//! Run configuration type table (slices 1-2 of the config editor,
//! EditConfigsDialog port): the declarative per-type form fields and the
//! `command_line` derivation, ported from `BUILTIN_TYPES`
//! (src/features/run/types.ts:606) and the per-language *Types.ts files.
//! Slice 2 adds the remaining builtin kinds; the declared gaps (needing
//! data the shell does not have, or custom forms) are tomcat (custom
//! form) and the plugin/docker types (services/runTypes.ts).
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
    Checkbox,
    /// The env editor trigger (slice 3's EnvDialog equivalent).
    Env,
    /// The before-launch rows with their add popup (slice 3).
    BeforeLaunch,
    /// A read-only computed value (`control: "output"` in the reference):
    /// the hint line a remote kind shows (jdwp agent args, dlv command).
    Output,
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
    /// Visible when the param key does NOT hold this value (celery's beat,
    /// go's non-test fields).
    pub visible_not: Option<(&'static str, &'static str)>,
    /// Visible when any of these (key, value) pairs matches (junit's
    /// class/method kinds share one key).
    pub visible_any: &'static [(&'static str, &'static str)],
    /// A dynamic visibility check the static pairs can't express
    /// (gradle/maven vm options depend on the task list).
    pub visible_fn: Option<VisibilityFn>,
    /// The value an Output control paints from the current params
    /// (`value:` on `control: "output"` fields, debugger/remote.ts).
    #[allow(clippy::type_complexity)]
    pub value_fn: Option<fn(&BTreeMap<String, String>) -> String>,
    /// An extra visibility guard: the field also needs this param key
    /// non-empty (shell's interpreter options, types.ts:73 `!!p.interpreter`).
    pub visible_non_empty: &'static str,
}

impl TypeField {
    /// A plain text field, the common shape.
    pub const fn text(key: &'static str, label: &'static str) -> Self {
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
            visible_not: None,
            visible_any: &[],
            visible_fn: None,
            value_fn: None,
            visible_non_empty: "",
        }
    }

    pub const fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    pub const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    pub const fn placeholder(mut self, placeholder: &'static str) -> Self {
        self.placeholder = placeholder;
        self
    }

    pub const fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }

    pub const fn visible(mut self, key: &'static str, value: &'static str) -> Self {
        self.visible_when = Some((key, value));
        self
    }

    pub const fn visible_not(mut self, key: &'static str, value: &'static str) -> Self {
        self.visible_not = Some((key, value));
        self
    }

    /// Visible when any listed (key, value) pair matches (junit's
    /// class/method kinds share the `testKind` key).
    pub const fn visible_any(mut self, pairs: &'static [(&'static str, &'static str)]) -> Self {
        self.visible_any = pairs;
        self
    }

    pub const fn visible_fn(mut self, f: fn(&BTreeMap<String, String>) -> bool) -> Self {
        self.visible_fn = Some(f);
        self
    }

    /// The value the Output control paints (`value:` in the reference).
    pub const fn value_fn(mut self, f: fn(&BTreeMap<String, String>) -> String) -> Self {
        self.value_fn = Some(f);
        self
    }

    pub const fn checkbox(mut self) -> Self {
        self.control = FieldControl::Checkbox;
        self
    }

    pub const fn select(mut self, options: &'static [(&'static str, &'static str)]) -> Self {
        self.control = FieldControl::Select;
        self.options = options;
        self
    }

    pub const fn textarea(mut self) -> Self {
        self.control = FieldControl::Textarea;
        self
    }

    /// An env-editor trigger field (slice 3).
    pub const fn env(mut self) -> Self {
        self.control = FieldControl::Env;
        self
    }

    /// A before-launch rows field (slice 3).
    pub const fn before_launch(mut self) -> Self {
        self.control = FieldControl::BeforeLaunch;
        self
    }

    /// Whether the field renders for `params` (`visible`, contributions.ts:2153).
    pub fn is_visible(&self, params: &BTreeMap<String, String>) -> bool {
        if !self.visible_non_empty.is_empty()
            && params.get(self.visible_non_empty).map(String::as_str).unwrap_or_default().trim().is_empty()
        {
            return false;
        }
        if let Some((key, value)) = self.visible_not
            && params.get(key).map(String::as_str) == Some(value)
        {
            return false;
        }
        if let Some((key, value)) = self.visible_when
            && params.get(key).map(String::as_str) != Some(value)
        {
            return false;
        }
        if !self.visible_any.is_empty()
            && !self.visible_any.iter().any(|(key, value)| params.get(*key).map(String::as_str) == Some(*value))
        {
            return false;
        }
        self.visible_fn.map(|f| f(params)).unwrap_or(true)
    }

    pub const fn visible_non_empty(mut self, key: &'static str) -> Self {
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
    /// `setEnv` (types.ts flask): environment the line carries; merged into
    /// the config's env by `with_params`.
    pub set_env: Vec<(String, String)>,
}

impl CommandLine {
    fn new(command: impl Into<String>, args: Vec<String>) -> Self {
        Self { command: command.into(), args, cwd: None, set_env: Vec::new() }
    }
}

/// A param-visibility predicate (`visibleWhen` functions in types.ts).
pub type VisibilityFn = fn(&BTreeMap<String, String>) -> bool;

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
    /// The debug adapter id the TS type names (`debugAdapter`), so a new
    /// config of the kind can run Debug; the port's debug adapter registry
    /// lives in ide-debug, registration is a runtime concern.
    pub debug_adapter: Option<&'static str>,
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
            debug_adapter: None,
        }
    }

    /// A debug-only type (`debugOnly`): remote kinds launch no process, the
    /// debugger attaches to one started elsewhere.
    const fn debug_only(mut self) -> Self {
        self.debug_only = true;
        self
    }

    /// The type's default params (`newConfigDefaults`, types.ts:814).
    pub fn default_params(&self) -> BTreeMap<String, String> {
        self.defaults.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    /// The command line `params` produce; `None` when the type defines
    /// none (compound, unity — `commandLine: () => null`, types.ts:538).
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
            // cypress (cypressType.ts:126): `npx cypress run --[component] --browser b --spec s …`.
            "cypress" => {
                let mut a = vec!["cypress".to_owned(), "run".to_owned()];
                if p("testingType") == "component" {
                    a.push("--component".to_owned());
                }
                if !trimmed("browser").is_empty() {
                    a.push("--browser".to_owned());
                    a.push(trimmed("browser").to_owned());
                }
                if !trimmed("spec").is_empty() {
                    a.push("--spec".to_owned());
                    a.push(trimmed("spec").to_owned());
                }
                a.extend(args("options"));
                let mut line = CommandLine::new("npx", a);
                line.cwd = non_empty(trimmed("packageDir"));
                Some(line)
            }
            // gradle/maven (types.ts buildToolType:446): [tasks] [arguments] + the
            // forked-JVM -D flags the goals/tasks opt into (jvmTypes.ts:256/:286).
            "gradle" | "maven" => {
                let maven = self.id == "maven";
                let (wrapper_unix, plain) = if maven { ("mvnw", "mvn") } else { ("gradlew", "gradle") };
                let uses_wrapper = p("wrapper") == "true";
                let plain_name = if uses_wrapper { wrapper_unix } else { plain };
                let command = {
                    let e = p("executable");
                    if !e.is_empty() && command_name(e) == plain_name { e.to_owned() } else { plain_name.to_owned() }
                };
                let mut a = args("tasks");
                a.extend(args("arguments"));
                a.extend(build_tool_jvm_args(self.id, params));
                let mut line = CommandLine::new(command, a);
                line.cwd = non_empty(trimmed("projectDir"));
                Some(line)
            }
            // godot (types.ts:161): `godot --path . [scene] …` in the project dir.
            "godot" => {
                let mut a = vec!["--path".to_owned(), ".".to_owned()];
                if !trimmed("scene").is_empty() {
                    a.push(trimmed("scene").to_owned());
                }
                a.extend(args("arguments"));
                let command = {
                    let e = p("executable");
                    if e.is_empty() { "godot".to_owned() } else { e.to_owned() }
                };
                let mut line = CommandLine::new(command, a);
                line.cwd = non_empty(trimmed("projectDir"));
                Some(line)
            }
            // flutter (flutterType.ts:310): `flutter run -t entry [-d device] [--mode] [--flavor=f] …`.
            "flutter" => {
                let mut a = vec!["run".to_owned(), "-t".to_owned()];
                a.push(if trimmed("entry").is_empty() {
                    "lib/main.dart".to_owned()
                } else {
                    trimmed("entry").to_owned()
                });
                if !trimmed("device").is_empty() {
                    a.push("-d".to_owned());
                    a.push(trimmed("device").to_owned());
                }
                if p("mode") == "profile" || p("mode") == "release" {
                    a.push(format!("--{}", p("mode")));
                }
                if !trimmed("flavor").is_empty() {
                    a.push(format!("--flavor={}", trimmed("flavor")));
                }
                a.extend(args("arguments"));
                let command = {
                    let e = p("executable");
                    if e.is_empty() { "flutter".to_owned() } else { e.to_owned() }
                };
                Some(CommandLine::new(command, a))
            }
            // xcode (xcodeType.ts:391): `xcodebuild -project|-workspace c -scheme s
            // [-configuration cfg]`; null without container+scheme.
            "xcode" => {
                let container = trimmed("container");
                let scheme = trimmed("scheme");
                if container.is_empty() || scheme.is_empty() {
                    return None;
                }
                let flag = if container.ends_with(".xcworkspace") { "-workspace" } else { "-project" };
                let mut a = vec![flag.to_owned(), container.to_owned(), "-scheme".to_owned(), scheme.to_owned()];
                let configuration = trimmed("configuration");
                if !configuration.is_empty() {
                    a.push("-configuration".to_owned());
                    a.push(configuration.to_owned());
                }
                Some(CommandLine::new("xcodebuild", a))
            }
            // unreal (types.ts:221): `<editor> <project>.uproject [args]`.
            "unreal" => {
                let command = {
                    let e = p("executable");
                    if e.is_empty() { "UnrealEditor.exe".to_owned() } else { e.to_owned() }
                };
                let mut a = vec![p("project").to_owned()];
                a.extend(args("arguments"));
                Some(CommandLine::new(command, a))
            }
            // pytest (types.ts:543): command + runner args + target + options.
            "pytest" => {
                let mut a = args("runnerArgs");
                a.extend(parse_args(p("target").trim()));
                a.extend(args("options"));
                let command = {
                    let c = trimmed("command");
                    if c.is_empty() { "pytest".to_owned() } else { c.to_owned() }
                };
                Some(CommandLine::new(command, a))
            }
            "python" | "unittest" | "doctest" => {
                let mut a = args("runnerArgs");
                match self.id {
                    "python" => {
                        let module = p("mode") == "module";
                        let target = if module { trimmed("module") } else { trimmed("script") };
                        if !target.is_empty() {
                            if module {
                                a.push("-m".to_owned());
                            }
                            a.push(target.to_owned());
                        }
                        a.extend(args("args"));
                    }
                    "unittest" => {
                        a.push("-m".to_owned());
                        a.push("unittest".to_owned());
                        a.extend(parse_args(p("target").trim()));
                        a.extend(args("options"));
                    }
                    _ => {
                        a.push("-m".to_owned());
                        a.push("doctest".to_owned());
                        a.extend(args("options"));
                        a.extend(parse_args(p("target").trim()));
                    }
                }
                let command = {
                    let c = trimmed("command");
                    if c.is_empty() { "python3".to_owned() } else { c.to_owned() }
                };
                Some(CommandLine::new(command, a))
            }
            // django-test (djangoTypes.ts:634): `python manage.py test [target] [--settings s] …`.
            "django-test" => {
                let mut a = args("runnerArgs");
                a.push("manage.py".to_owned());
                a.push("test".to_owned());
                a.extend(parse_args(p("target").trim()));
                if !trimmed("settings").is_empty() {
                    a.push("--settings".to_owned());
                    a.push(trimmed("settings").to_owned());
                }
                a.extend(args("options"));
                let command = {
                    let c = trimmed("command");
                    if c.is_empty() { "python3".to_owned() } else { c.to_owned() }
                };
                Some(CommandLine::new(command, a))
            }
            // flask (pythonWebTypes.ts:105): `python -m flask run …` + FLASK_* env.
            "flask" => {
                let mut a = args("runnerArgs");
                a.push("-m".to_owned());
                a.push("flask".to_owned());
                a.push("run".to_owned());
                let option = |a: &mut Vec<String>, key: &str, name: &str| {
                    let v = p(key).trim().to_owned();
                    if !v.is_empty() {
                        a.push(name.to_owned());
                        a.push(v);
                    }
                };
                option(&mut a, "host", "--host");
                option(&mut a, "port", "--port");
                a.extend(args("options"));
                let command = {
                    let c = trimmed("command");
                    if c.is_empty() { "python3".to_owned() } else { c.to_owned() }
                };
                let mut line = CommandLine::new(command, a);
                let app = trimmed("app");
                if !app.is_empty() {
                    line.set_env.push(("FLASK_APP".to_owned(), app.to_owned()));
                }
                if p("debug") == "true" {
                    line.set_env.push(("FLASK_DEBUG".to_owned(), "1".to_owned()));
                }
                Some(line)
            }
            // fastapi (pythonWebTypes.ts:143): `python -m uvicorn app [--reload] …`.
            "fastapi" => {
                let mut a = args("runnerArgs");
                a.push("-m".to_owned());
                a.push("uvicorn".to_owned());
                if !trimmed("app").is_empty() {
                    a.push(trimmed("app").to_owned());
                }
                if p("reload") == "true" {
                    a.push("--reload".to_owned());
                }
                let option = |a: &mut Vec<String>, key: &str, name: &str| {
                    let v = p(key).trim().to_owned();
                    if !v.is_empty() {
                        a.push(name.to_owned());
                        a.push(v);
                    }
                };
                option(&mut a, "host", "--host");
                option(&mut a, "port", "--port");
                a.extend(args("options"));
                let command = {
                    let c = trimmed("command");
                    if c.is_empty() { "python3".to_owned() } else { c.to_owned() }
                };
                Some(CommandLine::new(command, a))
            }
            // celery (celeryTypes.ts:251): `python -m celery -A app worker [-B]` or
            // `-A app call module.task --args j --kwargs j`.
            "celery" => {
                let mut a = args("runnerArgs");
                a.push("-m".to_owned());
                a.push("celery".to_owned());
                if p("mode") == "call" {
                    let module = trimmed("module");
                    let task = trimmed("task");
                    let app = {
                        let x = trimmed("app").to_owned();
                        if x.is_empty() { module.to_owned() } else { x }
                    };
                    if !app.is_empty() {
                        a.push("-A".to_owned());
                        a.push(app);
                    }
                    a.push("call".to_owned());
                    let joined = if module.is_empty() { task.to_owned() } else { format!("{module}.{task}") };
                    a.push(joined);
                    if !trimmed("taskArgs").is_empty() {
                        a.push("--args".to_owned());
                        a.push(trimmed("taskArgs").to_owned());
                    }
                    if !trimmed("taskKwargs").is_empty() {
                        a.push("--kwargs".to_owned());
                        a.push(trimmed("taskKwargs").to_owned());
                    }
                } else {
                    if !trimmed("app").is_empty() {
                        a.push("-A".to_owned());
                        a.push(trimmed("app").to_owned());
                    }
                    a.push("worker".to_owned());
                    if p("beat") == "true" {
                        a.push("-B".to_owned());
                    }
                }
                a.extend(args("options"));
                let command = {
                    let c = trimmed("command");
                    if c.is_empty() { "python3".to_owned() } else { c.to_owned() }
                };
                Some(CommandLine::new(command, a))
            }
            // ruby (rubyTypes.ts:438): `ruby [args] script [scriptArgs]`, or
            // `bundle exec ruby …` with the bundler flag.
            "ruby" => {
                let t = ruby_tool(params, "ruby");
                let mut a = t.1;
                a.extend(args("rubyArgs"));
                a.extend(parse_args(trimmed("script")));
                a.extend(args("scriptArgs"));
                Some(CommandLine::new(t.0, a))
            }
            // rake/rspec (rubyTypes.ts:492/:524): `rake [options] task` / `rspec [options] target`.
            "rake" | "rspec" => {
                let t = ruby_tool(params, self.id);
                let mut a = t.1;
                a.extend(args("options"));
                a.extend(parse_args(if self.id == "rake" { p("task") } else { p("target") }));
                Some(CommandLine::new(t.0, a))
            }
            // phpunit (phpunitTypes.ts:449): `phpunit [--configuration c] [--filter f] [options] [target]`.
            "phpunit" => {
                let mut a = Vec::new();
                if !trimmed("configuration").is_empty() {
                    a.push("--configuration".to_owned());
                    a.push(trimmed("configuration").to_owned());
                }
                if !trimmed("filter").is_empty() {
                    a.push("--filter".to_owned());
                    a.push(trimmed("filter").to_owned());
                }
                a.extend(args("options"));
                if !trimmed("target").is_empty() {
                    a.extend(parse_args(trimmed("target")));
                }
                let command = {
                    let c = trimmed("command");
                    if c.is_empty() { "vendor/bin/phpunit".to_owned() } else { c.to_owned() }
                };
                Some(CommandLine::new(command, a))
            }
            // dotnet (dotnetTypes.ts:19): `dotnet [watch --non-interactive] run
            // --project p [--framework f] [--configuration c] [--launch-profile l|--no-launch-profile] [-- args]`.
            "dotnet" => {
                let test = false;
                Some(dotnet_command(params, test))
            }
            // go / go-test (goTypes.ts:658): `go test [tool] [-run pattern] targets
            // [-args programArgs]` or `go build [tool] targets`.
            "go" | "go-test" => {
                let test = self.id == "go-test" || p("goKind") == "test";
                let mut a = Vec::new();
                let tool = args("toolArgs");
                if test {
                    a.push("test".to_owned());
                    a.extend(tool);
                    if !trimmed("pattern").is_empty() {
                        a.push("-run".to_owned());
                        a.push(trimmed("pattern").to_owned());
                    }
                    a.extend(go_targets(params));
                    if !trimmed("programArgs").is_empty() {
                        a.push("-args".to_owned());
                        a.extend(args("programArgs"));
                    }
                } else {
                    a.push("build".to_owned());
                    a.extend(tool);
                    a.extend(go_targets(params));
                }
                let command = {
                    let e = p("executable");
                    if e.is_empty() { "go".to_owned() } else { e.to_owned() }
                };
                Some(CommandLine::new(command, a))
            }
            // application / spring-boot (jvmTypes.ts:146): `java [vm] -cp ${classpath}
            // Main [--spring.profiles.active=p] [args]`.
            "application" | "spring-boot" => {
                let spring = self.id == "spring-boot";
                let main = trimmed("mainClass");
                let mut a = args("vmOptions");
                a.push("-cp".to_owned());
                a.push({
                    let c = p("classpath");
                    if c.is_empty() { "${classpath}".to_owned() } else { c.to_owned() }
                });
                if !main.is_empty() {
                    a.push(main.to_owned());
                }
                if spring {
                    let profiles = trimmed("activeProfiles");
                    if !profiles.is_empty() {
                        a.push(format!("--spring.profiles.active={profiles}"));
                    }
                }
                a.extend(args("programArgs"));
                let command = jre_command(params);
                Some(CommandLine::new(command, a))
            }
            // jar-application (jvmTypes.ts:206): `java [vm] -jar path [args]`.
            "jar-application" => {
                let mut a = args("vmOptions");
                a.push("-jar".to_owned());
                a.push(trimmed("jarPath").to_owned());
                a.extend(args("programArgs"));
                let command = jre_command(params);
                Some(CommandLine::new(command, a))
            }
            // unity (types.ts:607): debug-only, no command line.
            "unity" => None,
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

/// `wrapperCommand` (types.ts:441): the wrapper's unix spelling; Windows
/// variants are a launch-time concern (host OS), the editor stores the unix
/// name like the TS does off-Windows.
fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

/// `isSpringBootRun` + `isMavenTestGoal` (jvmTypes.ts:240-246): whether the
/// Maven goals pass the forked JVM's options/profiles through a -D property.
fn maven_forks(tasks: &[String]) -> bool {
    tasks.iter().any(|t| {
        t == "spring-boot:run"
            || t.ends_with(":spring-boot-maven-plugin:run")
            || matches!(
                t.as_str(),
                "test" | "verify" | "integration-test" | "surefire:test" | "failsafe:integration-test"
            )
    })
}

/// `joinPropertyArgs` (jvmTypes.ts:229): quote each arg only when needed.
fn join_property_args(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if !a.is_empty() && !a.contains([' ', '"', '\'']) {
                a.clone()
            } else if a.contains('"') {
                format!("'{a}'")
            } else {
                format!("\"{a}\"")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The forked-JVM -D flags a Gradle/Maven command line gains (jvmTypes.ts
/// mavenForkedJvm.args / gradleJvmArgs): the plain command line carries
/// them; Gradle's init-script injection happens at launch (prepareLaunch).
fn build_tool_jvm_args(kind: &str, params: &BTreeMap<String, String>) -> Vec<String> {
    let p = |key: &str| params.get(key).map(String::as_str).unwrap_or_default();
    let tasks = words(p("tasks"));
    let vm = parse_args(p("vmOptions"));
    let profiles = p("activeProfiles").trim();
    let mut out = Vec::new();
    if kind == "maven" {
        let spring_run = tasks.iter().any(|t| t == "spring-boot:run" || t.ends_with(":spring-boot-maven-plugin:run"));
        if spring_run {
            if !vm.is_empty() {
                out.push(format!("-Dspring-boot.run.jvmArguments={}", join_property_args(&vm)));
            }
            if !profiles.is_empty() {
                out.push(format!("-Dspring-boot.run.profiles={profiles}"));
            }
        } else if !vm.is_empty() && maven_forks(&tasks) {
            out.push(format!("-DargLine={}", join_property_args(&vm)));
        }
    } else {
        // Gradle has no command-line switch for them (an init script injects
        // them at launch); the saved line keeps them visible like the TS does.
        let jvm_task = tasks.iter().any(|t| {
            t.starts_with("test")
                || t.ends_with("Test")
                || t.ends_with(":bootRun")
                || t.ends_with(":run")
                || t.ends_with(":integrationTest")
                || t.ends_with(":check")
        });
        if jvm_task {
            out.extend(vm);
            if !profiles.is_empty() && tasks.iter().any(|t| t.ends_with("bootRun")) {
                out.push(format!("-Dspring.profiles.active={profiles}"));
            }
        }
    }
    out
}

/// `tool()` (rubyTypes.ts:339): `bundle exec <tool>` or the tool itself,
/// through `params.command` when it names one.
fn ruby_tool(params: &BTreeMap<String, String>, name: &str) -> (String, Vec<String>) {
    let p = |key: &str| params.get(key).map(String::as_str).unwrap_or_default();
    let bundler = p("bundler") == "true";
    let given = p("command").trim();
    let launcher = |want: &str| -> String {
        if given.is_empty() {
            return want.to_owned();
        }
        let current = command_name(given);
        if current == want || !matches!(current.as_str(), "ruby" | "bundle" | "rake" | "rspec") {
            return given.to_owned();
        }
        let dir = given.rsplit_once(['/', '\\']).map(|(d, _)| format!("{d}/")).unwrap_or_default();
        let exe = if given.to_lowercase().ends_with(".exe") { ".exe" } else { "" };
        format!("{dir}{want}{exe}")
    };
    if bundler { (launcher("bundle"), vec!["exec".to_owned(), name.to_owned()]) } else { (launcher(name), Vec::new()) }
}

/// `dotnetCommand` (dotnetTypes.ts:19).
fn dotnet_command(params: &BTreeMap<String, String>, test: bool) -> CommandLine {
    let p = |key: &str| params.get(key).map(String::as_str).unwrap_or_default();
    let command = {
        let e = p("executable");
        if e.is_empty() { "dotnet".to_owned() } else { e.to_owned() }
    };
    let mut a = Vec::new();
    if !test && p("watch") == "true" {
        a.push("watch".to_owned());
        a.push("--non-interactive".to_owned());
    }
    if test {
        a.push("test".to_owned());
        a.push(p("project").to_owned());
    } else {
        a.push("run".to_owned());
        a.push("--project".to_owned());
        a.push(p("project").to_owned());
    }
    let push_pair = |a: &mut Vec<String>, key: &str, flag: &str| {
        let v = p(key).trim();
        if !v.is_empty() {
            a.push(flag.to_owned());
            a.push(v.to_owned());
        }
    };
    push_pair(&mut a, "framework", "--framework");
    push_pair(&mut a, "configuration", "--configuration");
    if !test {
        let profile = p("launchProfile").trim();
        if profile.is_empty() {
            a.push("--no-launch-profile".to_owned());
        } else {
            a.push("--launch-profile".to_owned());
            a.push(profile.to_owned());
        }
    }
    if !p("programArgs").trim().is_empty() {
        a.push("--".to_owned());
        a.extend(parse_args(p("programArgs")));
    }
    CommandLine::new(command, a)
}

/// `goTargets` (goTypes.ts:662): the scope's targets; `file` splits on `|`.
fn go_targets(params: &BTreeMap<String, String>) -> Vec<String> {
    let p = |key: &str| params.get(key).map(String::as_str).unwrap_or_default();
    let target = {
        let t = p("target").trim();
        if t.is_empty() { ".".to_owned() } else { t.to_owned() }
    };
    if p("scope") == "file" {
        target.split('|').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
    } else {
        vec![target]
    }
}

/// `jreJava` (jvmTypes.ts:63): a JDK home's `bin/java`, the home itself when
/// it already names it.
fn jre_command(params: &BTreeMap<String, String>) -> String {
    let p = |key: &str| params.get(key).map(String::as_str).unwrap_or_default();
    let jre = p("jre").trim();
    if jre.is_empty() {
        let executable = p("executable");
        return if executable.is_empty() { "java".to_owned() } else { executable.to_owned() };
    }
    let lower = jre.to_lowercase();
    if lower.ends_with("bin/java") || lower.ends_with("bin/java.exe") {
        jre.to_owned()
    } else {
        let trimmed = jre.trim_end_matches(['/', '\\']);
        let exe = if lower.ends_with(".exe") || cfg!(windows) { "java.exe" } else { "java" };
        format!("{trimmed}/bin/{exe}")
    }
}

/// Gradle's forked-JVM visibility (jvmTypes.ts:288): a task that forks a JVM
/// (`bootRun`, `run`, `test`, `integrationTest`, `check`) or a test task.
fn gradle_jvm_visible(params: &BTreeMap<String, String>) -> bool {
    let task_forks = |t: &str| {
        t.starts_with("test")
            || t.ends_with("Test")
            || t.ends_with(":bootRun")
            || t.ends_with(":run")
            || t.ends_with(":integrationTest")
            || t.ends_with(":check")
    };
    words(params.get("tasks").map(String::as_str).unwrap_or_default()).iter().any(|t| task_forks(t))
}

/// Maven's forked-JVM visibility (jvmTypes.ts:258): spring-boot:run or a
/// test goal.
fn maven_jvm_visible(params: &BTreeMap<String, String>) -> bool {
    maven_forks(&words(params.get("tasks").map(String::as_str).unwrap_or_default()))
}

/// Gradle's Boot profiles visibility (jvmTypes.ts:291): a bootRun task.
fn gradle_profiles_visible(params: &BTreeMap<String, String>) -> bool {
    words(params.get("tasks").map(String::as_str).unwrap_or_default()).iter().any(|t| t.ends_with("bootRun"))
}

/// Maven's Boot profiles visibility (jvmTypes.ts:261): spring-boot:run.
fn maven_profiles_visible(params: &BTreeMap<String, String>) -> bool {
    words(params.get("tasks").map(String::as_str).unwrap_or_default())
        .iter()
        .any(|t| t == "spring-boot:run" || t.ends_with(":spring-boot-maven-plugin:run"))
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

const UNITY_FIELDS: &[TypeField] = &[];

// cypress (cypressType.ts:83)
const CYPRESS_TYPES: &[(&str, &str)] = &[("e2e", "End-to-end"), ("component", "Component")];
const CYPRESS_FIELDS: &[TypeField] = &[
    TypeField::text("packageDir", "Cypress project directory").mono().placeholder("Project root"),
    TypeField::text("testingType", "Testing type").select(CYPRESS_TYPES),
    TypeField::text("browser", "Browser").mono().placeholder("Electron"),
    TypeField::text("spec", "Specs").mono().placeholder("e.g. cypress/e2e/**/*.cy.ts"),
    TypeField::text("options", "Cypress options").mono().placeholder("e.g. --headed --config video=true"),
];

// gradle/maven (types.ts buildToolType:446)
const GRADLE_FIELDS: &[TypeField] = &[
    TypeField::text("projectDir", "Gradle project").mono().placeholder("Project root"),
    TypeField::text("tasks", "Tasks").mono().required(),
    TypeField::text("arguments", "Arguments").mono(),
    TypeField::text("vmOptions", "VM options")
        .textarea()
        .mono()
        .placeholder("e.g. -Xmx1g -Dkey=value --add-opens java.base/java.lang=ALL-UNNAMED")
        .visible_fn(gradle_jvm_visible),
    TypeField::text("activeProfiles", "Active profiles")
        .mono()
        .placeholder("e.g. dev,local")
        .visible_fn(gradle_profiles_visible),
    TypeField::text("wrapper", "Use the Gradle wrapper").checkbox(),
];
const MAVEN_FIELDS: &[TypeField] = &[
    TypeField::text("projectDir", "Maven project").mono().placeholder("Project root"),
    TypeField::text("tasks", "Goals").mono().required(),
    TypeField::text("arguments", "Arguments").mono(),
    TypeField::text("vmOptions", "VM options")
        .textarea()
        .mono()
        .placeholder("e.g. -Xmx1g -Dkey=value --add-opens java.base/java.lang=ALL-UNNAMED")
        .visible_fn(maven_jvm_visible),
    TypeField::text("activeProfiles", "Active profiles")
        .mono()
        .placeholder("e.g. dev,local")
        .visible_fn(maven_profiles_visible),
    TypeField::text("wrapper", "Use the Maven wrapper").checkbox(),
];

// godot (types.ts:161)
const GODOT_FIELDS: &[TypeField] = &[
    TypeField::text("projectDir", "Project directory").mono().placeholder("Project root (holds project.godot)"),
    TypeField::text("scene", "Scene").mono().placeholder("Main scene"),
    TypeField::text("arguments", "Arguments").mono().placeholder("Godot command line options, e.g. --debug-collisions"),
];

// flutter (flutterType.ts:268)
const FLUTTER_MODES: &[(&str, &str)] = &[("", "Debug"), ("profile", "Profile"), ("release", "Release")];
const FLUTTER_FIELDS: &[TypeField] = &[
    TypeField::text("entry", "Dart entrypoint").mono().placeholder("lib/main.dart"),
    TypeField::text("device", "Device").mono().placeholder("The device selected in the toolbar"),
    TypeField::text("mode", "Build mode").select(FLUTTER_MODES),
    TypeField::text("flavor", "Build flavor").mono().placeholder("e.g. dev"),
    TypeField::text("arguments", "Additional run args").mono().placeholder("e.g. --dart-define=KEY=value"),
    TypeField::text("attachArgs", "Additional attach args").mono(),
];

// xcode (xcodeType.ts:359)
const XCODE_FIELDS: &[TypeField] = &[
    TypeField::text("container", "Project or workspace").mono().required().placeholder("App.xcodeproj"),
    TypeField::text("scheme", "Scheme").required(),
    TypeField::text("configuration", "Build configuration").placeholder("The scheme's"),
    TypeField::text("simulator", "Simulator or device")
        .mono()
        .placeholder("A booted simulator, else the newest iPhone"),
    TypeField::text("arguments", "Launch arguments").mono(),
];

// unreal (types.ts:221)
const UNREAL_FIELDS: &[TypeField] = &[
    TypeField::text("project", "Project").mono().required().placeholder("…/Game.uproject"),
    TypeField::text("arguments", "Arguments").mono().placeholder("e.g. -game"),
];

// The python interpreter trio (pythonTypes.ts interpreterField + command +
// runnerArgs, shared by python/pytest/unittest/doctest/django/flask/fastapi/celery).
const INTERPRETER_OPTIONS: &[(&str, &str)] = &[("", "Project default"), ("custom", "Custom command")];
// pytest (types.ts:543)
const PYTEST_FIELDS: &[TypeField] = &[
    TypeField::text("command", "Command")
        .mono()
        .required()
        .placeholder("pytest")
        .hint("e.g. pytest, uv, poetry, .venv/bin/pytest, python"),
    TypeField::text("runnerArgs", "Runner arguments")
        .mono()
        .placeholder("run pytest")
        .hint("e.g. `run pytest` for uv/poetry, `-m pytest` for python; empty calls the command itself"),
    TypeField::text("target", "Target")
        .mono()
        .placeholder("tests")
        .hint("Directory, file or test id; empty runs the whole suite"),
    TypeField::text("options", "pytest options").mono().placeholder("e.g. -x -q --tb=short"),
];

// python (pythonTypes.ts:394)
const PY_MODES: &[(&str, &str)] = &[("script", "Script file"), ("module", "Module")];
const PYTHON_FIELDS: &[TypeField] = &[
    TypeField::text("mode", "Execute").select(PY_MODES),
    TypeField::text("script", "Script path").mono().required().placeholder("main.py").visible("mode", "script"),
    TypeField::text("module", "Module").mono().required().placeholder("uvicorn").visible("mode", "module"),
    TypeField::text("args", "Arguments").mono().placeholder("Space separated; quote with ' or \""),
    TypeField::text("interpreter", "Interpreter").select(INTERPRETER_OPTIONS),
    TypeField::text("command", "Command")
        .mono()
        .required()
        .placeholder("python3")
        .hint("e.g. python3, .venv/bin/python, uv, poetry")
        .visible("interpreter", "custom"),
    TypeField::text("runnerArgs", "Runner arguments")
        .mono()
        .placeholder("run python")
        .hint("e.g. `run python` for uv/poetry; empty calls the interpreter itself"),
];

// unittest (pythonTypes.ts:488)
const UNITTEST_FIELDS: &[TypeField] = &[
    TypeField::text("target", "Target")
        .mono()
        .placeholder("tests.test_models")
        .hint("Modules, classes or tests (tests.test_models.ModelTests.test_save), a file, or discover -s <folder>; empty discovers every test"),
    TypeField::text("options", "Options").mono().placeholder("e.g. -f --locals"),
    TypeField::text("command", "Command").mono().required().placeholder("python3").hint("e.g. python3, .venv/bin/python, uv, poetry"),
    TypeField::text("runnerArgs", "Runner arguments")
        .mono()
        .placeholder("run python")
        .hint("e.g. `run python` for uv/poetry; empty calls the interpreter itself"),
];

// doctest (pythonTypes.ts:555)
const DOCTEST_FIELDS: &[TypeField] = &[
    TypeField::text("target", "Target")
        .mono()
        .required()
        .placeholder("calc.py")
        .hint("Files, or a class or function in one: calc.py::Stock.take"),
    TypeField::text("options", "Options").mono().placeholder("e.g. -o ELLIPSIS -o NORMALIZE_WHITESPACE"),
    TypeField::text("command", "Command")
        .mono()
        .required()
        .placeholder("python3")
        .hint("e.g. python3, .venv/bin/python, uv, poetry"),
    TypeField::text("runnerArgs", "Runner arguments")
        .mono()
        .placeholder("run python")
        .hint("e.g. `run python` for uv/poetry; empty calls the interpreter itself"),
];

// django-test (djangoTypes.ts:593)
const DJANGO_FIELDS: &[TypeField] = &[
    TypeField::text("interpreter", "Interpreter").select(INTERPRETER_OPTIONS),
    TypeField::text("command", "Command")
        .mono()
        .required()
        .placeholder("python3")
        .hint("e.g. python3, .venv/bin/python, uv, poetry")
        .visible("interpreter", "custom"),
    TypeField::text("runnerArgs", "Runner arguments")
        .mono()
        .placeholder("run python")
        .hint("e.g. `run python` for uv/poetry; empty calls the interpreter itself"),
    TypeField::text("target", "Target")
        .mono()
        .placeholder("polls.tests")
        .hint("App labels, modules or dotted test paths; empty runs every test"),
    TypeField::text("settings", "Settings module")
        .mono()
        .placeholder("mysite.settings_test")
        .hint("Passed as --settings; empty keeps DJANGO_SETTINGS_MODULE or the default in manage.py"),
    TypeField::text("options", "Options").mono().placeholder("e.g. --keepdb --parallel"),
];

// flask (pythonWebTypes.ts:76)
const FLASK_FIELDS: &[TypeField] = &[
    TypeField::text("interpreter", "Interpreter").select(INTERPRETER_OPTIONS),
    TypeField::text("command", "Command")
        .mono()
        .required()
        .placeholder("python3")
        .hint("e.g. python3, .venv/bin/python, uv, poetry")
        .visible("interpreter", "custom"),
    TypeField::text("runnerArgs", "Runner arguments")
        .mono()
        .placeholder("run python")
        .hint("e.g. `run python` for uv/poetry; empty calls the interpreter itself"),
    TypeField::text("app", "Application")
        .mono()
        .placeholder("app")
        .hint("Set as FLASK_APP: a module or file, optionally with the app or factory (hello:create_app()); empty finds app.py or wsgi.py"),
    TypeField::text("debug", "Debug mode")
        .checkbox()
        .hint("FLASK_DEBUG=1: reload on code changes and show the interactive debugger in the browser"),
    TypeField::text("host", "Host").mono().placeholder("127.0.0.1"),
    TypeField::text("port", "Port").mono().placeholder("5000"),
    TypeField::text("options", "Additional options").mono().placeholder("e.g. --cert adhoc --extra-files config.toml"),
];

// fastapi (pythonWebTypes.ts:111)
const FASTAPI_FIELDS: &[TypeField] = &[
    TypeField::text("interpreter", "Interpreter").select(INTERPRETER_OPTIONS),
    TypeField::text("command", "Command")
        .mono()
        .required()
        .placeholder("python3")
        .hint("e.g. python3, .venv/bin/python, uv, poetry")
        .visible("interpreter", "custom"),
    TypeField::text("runnerArgs", "Runner arguments")
        .mono()
        .placeholder("run python")
        .hint("e.g. `run python` for uv/poetry; empty calls the interpreter itself"),
    TypeField::text("app", "Application")
        .mono()
        .required()
        .placeholder("main:app")
        .hint("The module and the FastAPI instance in it, module:attribute"),
    TypeField::text("reload", "Reload on code changes").checkbox(),
    TypeField::text("host", "Host").mono().placeholder("127.0.0.1"),
    TypeField::text("port", "Port").mono().placeholder("8000"),
    TypeField::text("options", "Additional options").mono().placeholder("e.g. --reload-dir app --log-level debug"),
];

// celery (celeryTypes.ts:179)
const CELERY_MODES: &[(&str, &str)] = &[("worker", "Worker"), ("call", "Enqueue task")];
const CELERY_FIELDS: &[TypeField] = &[
    TypeField::text("mode", "Run").select(CELERY_MODES),
    TypeField::text("app", "Celery app").mono().placeholder("proj").hint(
        "Module of the Celery app (proj, proj.celery:app), passed as -A; to send a task, empty uses the task's module",
    ),
    TypeField::text("beat", "Run Beat scheduler").checkbox().visible_not("mode", "call"),
    TypeField::text("module", "Module").mono().placeholder("proj.tasks").visible("mode", "call"),
    TypeField::text("task", "Task").mono().required().placeholder("add").visible("mode", "call"),
    TypeField::text("taskArgs", "Task args").mono().placeholder("[2, 3]").visible("mode", "call"),
    TypeField::text("taskKwargs", "Task kwargs").mono().placeholder("{\"x\": 1}").visible("mode", "call"),
    TypeField::text("options", "Parameters").mono().placeholder("e.g. --loglevel INFO"),
    TypeField::text("interpreter", "Interpreter").select(INTERPRETER_OPTIONS),
    TypeField::text("command", "Command")
        .mono()
        .required()
        .placeholder("python3")
        .hint("e.g. python3, .venv/bin/python, uv, poetry")
        .visible("interpreter", "custom"),
    TypeField::text("runnerArgs", "Runner arguments")
        .mono()
        .placeholder("run python")
        .hint("e.g. `run python` for uv/poetry; empty calls the interpreter itself"),
];

// ruby/rake/rspec (rubyTypes.ts)
const RUBY_FIELDS: &[TypeField] = &[
    TypeField::text("script", "Ruby script").mono().required().placeholder("e.g. bin/rails or lib/app.rb"),
    TypeField::text("scriptArgs", "Script arguments").mono().placeholder("e.g. server -p 3000"),
    TypeField::text("rubyArgs", "Ruby arguments").mono().placeholder("e.g. -Ilib -w"),
    TypeField::text("bundler", "Run with Bundler (bundle exec)").checkbox(),
    TypeField::text("command", "Launcher")
        .mono()
        .placeholder("ruby")
        .hint("Path of the tool (bundle when run with Bundler); empty uses the interpreter from Settings › Ruby"),
];
const RAKE_FIELDS: &[TypeField] = &[
    TypeField::text("task", "Task")
        .mono()
        .placeholder("default")
        .hint("Task name with arguments, e.g. db:migrate or test TEST=test/a_test.rb; empty runs the default task"),
    TypeField::text("options", "Rake options").mono().placeholder("e.g. --trace"),
    TypeField::text("bundler", "Run with Bundler (bundle exec)").checkbox(),
    TypeField::text("command", "Launcher")
        .mono()
        .placeholder("rake")
        .hint("Path of the tool (bundle when run with Bundler); empty uses the interpreter from Settings › Ruby"),
];
const RSPEC_FIELDS: &[TypeField] = &[
    TypeField::text("target", "Target")
        .mono()
        .placeholder("e.g. spec")
        .hint("Directory, file or file:line; empty runs the whole suite"),
    TypeField::text("options", "RSpec options").mono().placeholder("e.g. --format documentation --fail-fast"),
    TypeField::text("bundler", "Run with Bundler (bundle exec)").checkbox(),
    TypeField::text("command", "Launcher")
        .mono()
        .placeholder("rspec")
        .hint("Path of the tool (bundle when run with Bundler); empty uses the interpreter from Settings › Ruby"),
];

// phpunit (phpunitTypes.ts:410)
const PHPUNIT_FIELDS: &[TypeField] = &[
    TypeField::text("command", "Command")
        .mono()
        .required()
        .placeholder("vendor/bin/phpunit")
        .hint("e.g. vendor/bin/phpunit, phpunit, vendor/bin/pest"),
    TypeField::text("target", "Target")
        .mono()
        .placeholder("tests/Unit")
        .hint("Test file or directory; empty runs the suites of the configuration file"),
    TypeField::text("configuration", "Configuration file")
        .mono()
        .placeholder("phpunit.xml")
        .hint("Passed as --configuration; empty lets PHPUnit find phpunit.xml(.dist)"),
    TypeField::text("filter", "Test filter")
        .mono()
        .placeholder("CalculatorTest::testAdd")
        .hint("Passed as --filter: a test name or a regular expression"),
    TypeField::text("options", "PHPUnit options").mono().placeholder("e.g. --stop-on-failure --testsuite unit"),
];

// dotnet (dotnetTypes.ts:102)
const DOTNET_FIELDS: &[TypeField] = &[
    TypeField::text("project", ".NET project").mono().required(),
    TypeField::text("framework", "Target framework").mono(),
    TypeField::text("launchProfile", "Launch profile").mono().hint("Empty disables launch profiles"),
    TypeField::text("programArgs", "Program arguments").mono().hint("Empty uses the launch profile's arguments"),
    TypeField::text("watch", "Run with dotnet watch")
        .checkbox()
        .hint("Applies saved changes with hot reload or restarts the app. Debug runs without it"),
];

// go / go-test (goTypes.ts:622)
const GO_KINDS: &[(&str, &str)] = &[("build", "Go Build"), ("test", "Go Test")];
const GO_SCOPES: &[(&str, &str)] = &[("directory", "Directory"), ("file", "File"), ("package", "Package")];
const GO_FIELDS: &[TypeField] = &[
    TypeField::text("goKind", "Go configuration").select(GO_KINDS),
    TypeField::text("scope", "Run kind").select(GO_SCOPES),
    TypeField::text("target", "Target").mono().required(),
    TypeField::text("outputDir", "Output directory").mono().visible_not("goKind", "test"),
    TypeField::text("runAfterBuild", "Run after build").checkbox().visible_not("goKind", "test"),
    TypeField::text("pattern", "Pattern").mono().visible("goKind", "test"),
    TypeField::text("toolArgs", "Go tool arguments").mono(),
    TypeField::text("useTags", "Use all custom build tags").checkbox(),
    TypeField::text("programArgs", "Program arguments").mono(),
    TypeField::text("module", "Module").mono().placeholder("Project root"),
];

// application / spring-boot / jar-application (jvmTypes.ts)
const JVM_CLASSPATHS: &[(&str, &str)] =
    &[("${classpath}", "Runtime classpath of the module"), ("${testClasspath}", "Test classpath of the module")];
const JRE_OPTIONS: &[(&str, &str)] = &[("", "Default (the module's JDK)")];
const MODULE_OPTIONS: &[(&str, &str)] = &[("", "Find by main class")];
const APPLICATION_FIELDS: &[TypeField] = &[
    TypeField::text("mainClass", "Main class").mono().required().placeholder("e.g. com.example.Application"),
    TypeField::text("vmOptions", "VM options")
        .textarea()
        .mono()
        .placeholder("e.g. -Xmx1g -Dkey=value --add-opens java.base/java.lang=ALL-UNNAMED"),
    TypeField::text("programArgs", "Program arguments").mono(),
    TypeField::text("jre", "JRE").select(JRE_OPTIONS),
    TypeField::text("enhancedClassRedefinition", "Enhanced class redefinition")
        .checkbox()
        .hint("When debugging on JetBrains Runtime, Reload Changed Classes can also add or remove methods and fields"),
    TypeField::text("module", "Use classpath of module").select(MODULE_OPTIONS),
    TypeField::text("classpath", "Classpath").select(JVM_CLASSPATHS),
];
const SPRING_FIELDS: &[TypeField] = &[
    TypeField::text("mainClass", "Main class").mono().required().placeholder("e.g. com.example.Application"),
    TypeField::text("vmOptions", "VM options")
        .textarea()
        .mono()
        .placeholder("e.g. -Xmx1g -Dkey=value --add-opens java.base/java.lang=ALL-UNNAMED"),
    TypeField::text("programArgs", "Program arguments").mono(),
    TypeField::text("activeProfiles", "Active profiles")
        .mono()
        .placeholder("e.g. dev,local")
        .hint("Comma separated; passed as --spring.profiles.active"),
    TypeField::text("jre", "JRE").select(JRE_OPTIONS),
    TypeField::text("enhancedClassRedefinition", "Enhanced class redefinition")
        .checkbox()
        .hint("When debugging on JetBrains Runtime, Reload Changed Classes can also add or remove methods and fields"),
    TypeField::text("module", "Use classpath of module").select(MODULE_OPTIONS),
    TypeField::text("classpath", "Classpath").select(JVM_CLASSPATHS),
];
const JAR_FIELDS: &[TypeField] = &[
    TypeField::text("jarPath", "Path to JAR").mono().required(),
    TypeField::text("vmOptions", "VM options")
        .textarea()
        .mono()
        .placeholder("e.g. -Xmx1g -Dkey=value --add-opens java.base/java.lang=ALL-UNNAMED"),
    TypeField::text("programArgs", "Program arguments").mono(),
    TypeField::text("jre", "JRE").select(&[("", "Default (the project's JDK)")]),
];

/// `jdwpAgentArgs` (debugger/remote.ts:54): the agent the remote JVM is
/// started with. Attach: the JVM listens (`server=y`); JDK 9+ binds only to
/// localhost unless the address names a host, hence `*:`. Listen: the JVM
/// connects to the IDE.
fn jdwp_agent_args(params: &BTreeMap<String, String>) -> String {
    let p = |key: &str| params.get(key).map(String::as_str).unwrap_or_default();
    let mode = if p("mode") == "listen" { "listen" } else { "attach" };
    let jdk = {
        let j = p("jdk");
        if j.is_empty() { "9" } else { j }
    };
    let port = parse_port(p("port")).unwrap_or(5005);
    let host = {
        let h = p("host").trim();
        if h.is_empty() { "localhost" } else { h }
    };
    let opts = if mode == "listen" {
        format!("transport=dt_socket,server=n,address={host}:{port},suspend=y")
    } else {
        format!(
            "transport=dt_socket,server=y,suspend=n,address={prefix}{port}",
            prefix = if jdk == "9" { "*:" } else { "" }
        )
    };
    if jdk == "1.4" { format!("-Xdebug -Xrunjdwp:{opts}") } else { format!("-agentlib:jdwp={opts}") }
}

/// `parsePort` (debugger/remote.ts:24): a TCP port, or `None`.
fn parse_port(value: &str) -> Option<u16> {
    let v = value.trim();
    if v.is_empty() || !v.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    v.parse::<u16>().ok().filter(|n| (1..=65535).contains(n))
}

/// `delveServerCommand` (debugger/remote.ts:121).
fn delve_server_command(params: &BTreeMap<String, String>) -> String {
    let port = params.get("port").map(String::as_str).unwrap_or_default();
    let port = parse_port(port).unwrap_or(2345);
    format!("dlv debug --headless --listen=:{port} --api-version=2 --accept-multiclient")
}

/// `debugpyServerCommand` (debugger/remote.ts:168).
fn debugpy_server_command(params: &BTreeMap<String, String>) -> String {
    let port = parse_port(params.get("port").map(String::as_str).unwrap_or_default()).unwrap_or(5678);
    format!("python -m debugpy --listen 0.0.0.0:{port} --wait-for-client app.py")
}

/// `debugpyConnectLine` (debugger/remote.ts:201); the host normalisation
/// (`connectHost`, remote.ts:230) is a launch-path concern, the field paints
/// the given host verbatim.
fn debugpy_connect_line(params: &BTreeMap<String, String>) -> String {
    let port = parse_port(params.get("port").map(String::as_str).unwrap_or_default()).unwrap_or(5678);
    let host = {
        let h = params.get("host").map(String::as_str).unwrap_or_default().trim();
        if h.is_empty() { "localhost" } else { h }
    };
    format!("import debugpy; debugpy.connect((\"{host}\", {port})); debugpy.wait_for_client()")
}

/// `nodeInspectCommand` (debugger/remote.ts:271).
fn node_inspect_command(params: &BTreeMap<String, String>) -> String {
    let port = parse_port(params.get("port").map(String::as_str).unwrap_or_default()).unwrap_or(9229);
    let tool = if params.get("restart").map(String::as_str) == Some("true") { "nodemon" } else { "node" };
    format!("{tool} --inspect=0.0.0.0:{port} app.js")
}

/// `xdebugCommand` (debugger/remote.ts:309).
fn xdebug_command(params: &BTreeMap<String, String>) -> String {
    let port = parse_port(params.get("port").map(String::as_str).unwrap_or_default()).unwrap_or(9003);
    format!("php -dxdebug.mode=debug -dxdebug.start_with_request=yes -dxdebug.client_port={port} script.php")
}

/// The remote/debug kinds' shared `host`/`port` fields and the local/remote
/// root pair (debugger/remote.ts:31-40, :125-138).
/// The shared `host` field (remote.ts:31).
const fn remote_host_field() -> TypeField {
    TypeField::text("host", "Host").mono().required()
}

/// The shared `port` field (remote.ts:32); the range check lives in the
/// hint text, the form validates on its own surface.
const fn remote_port_field() -> TypeField {
    TypeField::text("port", "Port").mono().required().hint("Port must be a number from 1 to 65535")
}
const LOCAL_ROOT_FIELD: TypeField = TypeField::text("localRoot", "Local root").mono().placeholder("Project root");
/// The remote root field (`remoteRootField`, remote.ts:132) is a builder at
/// use sites: a const fn cannot be a method chain here, so each kind's fields
/// spell it out.
const fn remote_root(placeholder: &'static str) -> TypeField {
    TypeField::text("remoteRoot", "Remote root")
        .mono()
        .placeholder(placeholder)
        .hint("Where the project's sources are on the remote machine, when the paths differ")
}

// remote-jvm (debugger/remote.ts:67)
const JDWP_MODES: &[(&str, &str)] = &[("attach", "Attach to remote JVM"), ("listen", "Listen to remote JVM")];
const JDK_VERSIONS: &[(&str, &str)] = &[("9", "JDK 9 or later"), ("5", "JDK 5 - 8"), ("1.4", "JDK 1.4.x")];
const REMOTE_JVM_FIELDS: &[TypeField] = &[
    TypeField::text("mode", "Debugger mode").select(JDWP_MODES),
    remote_host_field(),
    remote_port_field(),
    TypeField::text("jdk", "JDK version of the remote JVM").select(JDK_VERSIONS),
    TypeField {
        key: "args",
        label: "Command line arguments for remote JVM",
        control: FieldControl::Output,
        hint: "Add to the remote JVM's command line (or JAVA_TOOL_OPTIONS)",
        ..TypeField::text("args", "Command line arguments for remote JVM").mono().value_fn(jdwp_agent_args)
    },
    TypeField::text("module", "Use module classpath")
        .mono()
        .placeholder("Project root")
        .hint("Module directory whose sources the debugger shows"),
];

// go-remote (debugger/remote.ts:140)
const GO_REMOTE_FIELDS: &[TypeField] = &[
    remote_host_field(),
    remote_port_field(),
    TypeField {
        key: "hint",
        label: "Start the remote side with",
        control: FieldControl::Output,
        hint: "Delve 1.7.3 or later; dlv exec ./app or dlv attach <pid> take the same flags",
        ..TypeField::text("hint", "Start the remote side with").mono().value_fn(delve_server_command)
    },
    LOCAL_ROOT_FIELD,
    remote_root("e.g. /go/src/app"),
];

// python-remote (debugger/remote.ts:172)
const PYTHON_REMOTE_FIELDS: &[TypeField] = &[
    remote_host_field(),
    remote_port_field(),
    TypeField {
        key: "hint",
        label: "Start the remote side with",
        control: FieldControl::Output,
        hint: "pip install debugpy on the remote machine",
        ..TypeField::text("hint", "Start the remote side with").mono().value_fn(debugpy_server_command)
    },
    LOCAL_ROOT_FIELD,
    remote_root("e.g. /app"),
];

// python-debug-server (debugger/remote.ts:235); the connect line needs the
// host normalisation the launch path owns (connectHost, remote.ts:230), so
// the field paints the raw host verbatim like the other hint values.
const PYTHON_DEBUG_SERVER_FIELDS: &[TypeField] = &[
    TypeField::text("host", "IDE host name")
        .mono()
        .required()
        .hint("The address the program connects to. For a loopback host (localhost, 127.x, ::1) the IDE listens on loopback only; for any other host it listens on all network interfaces, where anyone who reaches the port can connect"),
    remote_port_field(),
    TypeField {
        key: "hint",
        label: "Add to the program",
        control: FieldControl::Output,
        hint: "pip install debugpy where the program runs, the same version as the IDE's debugger",
        ..TypeField::text("hint", "Add to the program").mono().value_fn(debugpy_connect_line)
    },
    LOCAL_ROOT_FIELD,
    remote_root("e.g. /app"),
];

// node-remote (debugger/remote.ts:275)
const NODE_REMOTE_FIELDS: &[TypeField] = &[
    remote_host_field(),
    remote_port_field(),
    TypeField {
        key: "hint",
        label: "Start the remote side with",
        control: FieldControl::Output,
        ..TypeField::text("hint", "Start the remote side with").mono().value_fn(node_inspect_command)
    },
    TypeField::text("restart", "Reconnect automatically").checkbox().hint(
        "When the process restarts (nodemon, node --watch, tsx watch), attach to it again with the same breakpoints",
    ),
    LOCAL_ROOT_FIELD,
    remote_root("e.g. /usr/src/app"),
];

// php-remote (debugger/remote.ts:313)
const PHP_REMOTE_FIELDS: &[TypeField] = &[
    remote_port_field(),
    TypeField {
        key: "hint",
        label: "Start the remote side with",
        control: FieldControl::Output,
        hint: "For web requests: the XDEBUG_SESSION cookie or query parameter; point xdebug.client_host at this machine when PHP runs in a container",
        ..TypeField::text("hint", "Start the remote side with").mono().value_fn(xdebug_command)
    },
    LOCAL_ROOT_FIELD,
    remote_root("e.g. /var/www/html"),
];

// godot-attach (debugger/remote.ts:340); the "Before attaching" hint is a
// fixed line in the reference, params cannot change it.
const GODOT_ATTACH_FIELDS: &[TypeField] = &[
    remote_host_field(),
    remote_port_field(),
    TypeField {
        key: "hint",
        label: "Before attaching",
        control: FieldControl::Output,
        ..TypeField::text("hint", "Before attaching")
            .value_fn(|_| "Open the project in the Godot editor and run a scene (F5 / F6)".to_owned())
    },
];

// js-browser (debugger/browser.ts:24)
const BROWSERS: &[(&str, &str)] = &[("chrome", "Chrome"), ("edge", "Edge")];
const JS_BROWSER_FIELDS: &[TypeField] = &[
    TypeField::text("url", "URL")
        .mono()
        .required()
        .hint("Enter an http, https or file URL; start the page's server first, e.g. the dev script of package.json"),
    TypeField::text("browser", "Browser").select(BROWSERS),
    TypeField::text("webRoot", "Web root").mono().placeholder("Project root").hint("Folder whose files the URL serves"),
];

// junit (run/junitType.ts:85); the module list is project state (the TS
// loads it async), so the module field stays a plain text field.
const JUNIT_KINDS: &[(&str, &str)] = &[
    ("all", "All in module"),
    ("package", "All in package"),
    ("class", "Class"),
    ("method", "Method"),
    ("pattern", "Pattern"),
];
const JUNIT_FIELDS: &[TypeField] = &[
    TypeField::text("module", "Module").mono().placeholder("."),
    TypeField::text("testKind", "Test kind").select(JUNIT_KINDS),
    TypeField::text("packageName", "Package")
        .mono()
        .required()
        .placeholder("e.g. com.example.service")
        .visible("testKind", "package"),
    TypeField::text("className", "Class")
        .mono()
        .required()
        .placeholder("e.g. com.example.service.UserServiceTest")
        .visible_any(&[("testKind", "class"), ("testKind", "method")]),
    TypeField::text("methodName", "Method")
        .mono()
        .required()
        .placeholder("e.g. createsUser")
        .visible("testKind", "method"),
    TypeField::text("pattern", "Pattern")
        .mono()
        .required()
        .placeholder("e.g. *IT, com.example.**.*Test")
        .hint("Test class names or patterns, comma separated")
        .visible("testKind", "pattern"),
    TypeField::text("vmOptions", "VM options")
        .textarea()
        .mono()
        .placeholder("e.g. -Xmx1g -Dkey=value --add-opens java.base/java.lang=ALL-UNNAMED")
        .hint("Passed to the JVM that runs the tests, not to Maven or Gradle"),
];

// dotnet-test (run/dotnetTypes.ts:190): the dotnet type's project fields
// (`dotnetProjectType.fields.slice(0, 2)`) plus the test arguments field, with
// the runner the launch path resolves.
const DOTNET_TEST_FIELDS: &[TypeField] = &[
    TypeField::text("project", ".NET project").mono().required(),
    TypeField::text("framework", "Target framework").mono(),
    TypeField::text("programArgs", "Test arguments").mono(),
];

/// `BUILTIN_TYPES` (types.ts:606) — all builtin kinds the shell's editor
/// knows. Kinds without a row here fall back to the generic single-command
/// form (the "Command" field every unlisted kind shows, ConfigForm:770);
/// the declared slice-2 gaps (tomcat and the plugin/docker kinds,
/// services/runTypes.ts) are listed in the module doc. The wave-12 kinds
/// (debugger/remote.ts, browser.ts, junitType.ts, dotnetTypes.ts) are data
/// rows only: their launch paths (attach/listen requests, the JUnit
/// command line against the module's build, dotnet test's runner argument
/// placement) are runtime concerns the port has not ported yet, so their
/// `command_line` stays `None` and Debug depends on the adapter registry.
pub const TYPES: &[ConfigType] = &[
    ConfigType {
        id: "unity",
        label: "Unity Editor",
        fields: UNITY_FIELDS,
        debug_only: true,
        ..ConfigType::simple("unity", "Unity Editor", UNITY_FIELDS)
    },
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
        id: "cypress",
        label: "Cypress",
        fields: CYPRESS_FIELDS,
        defaults: &[("testingType", "e2e")],
        owns_working_directory: true,
        ..ConfigType::simple("cypress", "Cypress", CYPRESS_FIELDS)
    },
    ConfigType {
        id: "gradle",
        label: "Gradle",
        fields: GRADLE_FIELDS,
        defaults: &[("wrapper", "true")],
        owns_working_directory: true,
        ..ConfigType::simple("gradle", "Gradle", GRADLE_FIELDS)
    },
    ConfigType {
        id: "maven",
        label: "Maven",
        fields: MAVEN_FIELDS,
        defaults: &[],
        owns_working_directory: true,
        ..ConfigType::simple("maven", "Maven", MAVEN_FIELDS)
    },
    ConfigType {
        id: "godot",
        label: "Godot",
        fields: GODOT_FIELDS,
        owns_working_directory: true,
        ..ConfigType::simple("godot", "Godot", GODOT_FIELDS)
    },
    ConfigType {
        id: "flutter",
        label: "Flutter",
        fields: FLUTTER_FIELDS,
        defaults: &[("entry", "lib/main.dart")],
        ..ConfigType::simple("flutter", "Flutter", FLUTTER_FIELDS)
    },
    ConfigType::simple("xcode", "Xcode App", XCODE_FIELDS),
    ConfigType::simple("unreal", "Unreal Engine", UNREAL_FIELDS),
    ConfigType {
        id: "python",
        label: "Python",
        fields: PYTHON_FIELDS,
        defaults: &[("mode", "script"), ("command", "python3")],
        ..ConfigType::simple("python", "Python", PYTHON_FIELDS)
    },
    ConfigType {
        id: "pytest",
        label: "pytest",
        fields: PYTEST_FIELDS,
        defaults: &[("command", "pytest")],
        ..ConfigType::simple("pytest", "pytest", PYTEST_FIELDS)
    },
    ConfigType {
        id: "unittest",
        label: "Python unittest",
        fields: UNITTEST_FIELDS,
        defaults: &[("command", "python3")],
        ..ConfigType::simple("unittest", "Python unittest", UNITTEST_FIELDS)
    },
    ConfigType {
        id: "doctest",
        label: "Python doctest",
        fields: DOCTEST_FIELDS,
        defaults: &[("command", "python3")],
        ..ConfigType::simple("doctest", "Python doctest", DOCTEST_FIELDS)
    },
    ConfigType::simple("ruby", "Ruby", RUBY_FIELDS),
    ConfigType {
        id: "rake",
        label: "Rake",
        fields: RAKE_FIELDS,
        defaults: &[("bundler", "true")],
        ..ConfigType::simple("rake", "Rake", RAKE_FIELDS)
    },
    ConfigType {
        id: "rspec",
        label: "RSpec",
        fields: RSPEC_FIELDS,
        defaults: &[("bundler", "true")],
        ..ConfigType::simple("rspec", "RSpec", RSPEC_FIELDS)
    },
    ConfigType {
        id: "django-test",
        label: "Django tests",
        fields: DJANGO_FIELDS,
        defaults: &[("command", "python3")],
        ..ConfigType::simple("django-test", "Django tests", DJANGO_FIELDS)
    },
    ConfigType {
        id: "flask",
        label: "Flask server",
        fields: FLASK_FIELDS,
        defaults: &[("command", "python3"), ("debug", "true")],
        ..ConfigType::simple("flask", "Flask server", FLASK_FIELDS)
    },
    ConfigType {
        id: "fastapi",
        label: "FastAPI",
        fields: FASTAPI_FIELDS,
        defaults: &[("command", "python3"), ("app", "main:app"), ("reload", "true")],
        ..ConfigType::simple("fastapi", "FastAPI", FASTAPI_FIELDS)
    },
    ConfigType {
        id: "celery",
        label: "Celery",
        fields: CELERY_FIELDS,
        defaults: &[("mode", "worker"), ("command", "python3")],
        ..ConfigType::simple("celery", "Celery", CELERY_FIELDS)
    },
    ConfigType::simple("phpunit", "PHPUnit", PHPUNIT_FIELDS),
    ConfigType::simple("dotnet", ".NET Project", DOTNET_FIELDS),
    ConfigType {
        id: "go",
        label: "Go Build",
        fields: GO_FIELDS,
        defaults: &[
            ("goKind", "build"),
            ("scope", "package"),
            ("target", "."),
            ("runAfterBuild", "true"),
            ("useTags", "true"),
        ],
        ..ConfigType::simple("go", "Go Build", GO_FIELDS)
    },
    ConfigType {
        id: "go-test",
        label: "Go Test",
        fields: GO_FIELDS,
        defaults: &[("goKind", "test"), ("scope", "package"), ("target", "."), ("useTags", "true")],
        ..ConfigType::simple("go-test", "Go Test", GO_FIELDS)
    },
    ConfigType {
        id: "application",
        label: "Application",
        fields: APPLICATION_FIELDS,
        defaults: &[("classpath", "${classpath}")],
        ..ConfigType::simple("application", "Application", APPLICATION_FIELDS)
    },
    ConfigType {
        id: "spring-boot",
        label: "Spring Boot",
        fields: SPRING_FIELDS,
        defaults: &[("classpath", "${classpath}")],
        ..ConfigType::simple("spring-boot", "Spring Boot", SPRING_FIELDS)
    },
    ConfigType::simple("jar-application", "JAR Application", JAR_FIELDS),
    // The wave-12 kinds: data rows only, their launch paths are runtime
    // concerns the port has not ported yet (see the TYPES doc above).
    ConfigType {
        id: "remote-jvm",
        label: "Remote JVM Debug",
        fields: REMOTE_JVM_FIELDS,
        defaults: &[("mode", "attach"), ("host", "localhost"), ("port", "5005"), ("jdk", "9")],
        debug_adapter: Some("java-debug"),
        ..ConfigType::simple("remote-jvm", "Remote JVM Debug", REMOTE_JVM_FIELDS).debug_only()
    },
    ConfigType {
        id: "go-remote",
        label: "Go Remote",
        fields: GO_REMOTE_FIELDS,
        defaults: &[("host", "localhost"), ("port", "2345")],
        debug_adapter: Some("delve"),
        ..ConfigType::simple("go-remote", "Go Remote", GO_REMOTE_FIELDS).debug_only()
    },
    ConfigType {
        id: "python-remote",
        label: "Python Remote Debug (debugpy)",
        fields: PYTHON_REMOTE_FIELDS,
        defaults: &[("host", "localhost"), ("port", "5678")],
        debug_adapter: Some("debugpy"),
        ..ConfigType::simple("python-remote", "Python Remote Debug (debugpy)", PYTHON_REMOTE_FIELDS).debug_only()
    },
    ConfigType {
        id: "python-debug-server",
        label: "Python Debug Server",
        fields: PYTHON_DEBUG_SERVER_FIELDS,
        defaults: &[("host", "localhost"), ("port", "5678")],
        debug_adapter: Some("debugpy"),
        ..ConfigType::simple("python-debug-server", "Python Debug Server", PYTHON_DEBUG_SERVER_FIELDS).debug_only()
    },
    ConfigType {
        id: "node-remote",
        label: "Attach to Node.js",
        fields: NODE_REMOTE_FIELDS,
        defaults: &[("host", "localhost"), ("port", "9229")],
        debug_adapter: Some("js-debug"),
        ..ConfigType::simple("node-remote", "Attach to Node.js", NODE_REMOTE_FIELDS).debug_only()
    },
    ConfigType {
        id: "php-remote",
        label: "PHP Remote Debug (Xdebug)",
        fields: PHP_REMOTE_FIELDS,
        defaults: &[("port", "9003")],
        debug_adapter: Some("php-debug"),
        ..ConfigType::simple("php-remote", "PHP Remote Debug (Xdebug)", PHP_REMOTE_FIELDS).debug_only()
    },
    ConfigType {
        id: "godot-attach",
        label: "Attach to Godot",
        fields: GODOT_ATTACH_FIELDS,
        defaults: &[("host", "localhost"), ("port", "6006")],
        debug_adapter: Some("godot"),
        ..ConfigType::simple("godot-attach", "Attach to Godot", GODOT_ATTACH_FIELDS).debug_only()
    },
    ConfigType {
        id: "js-browser",
        label: "JavaScript Debug",
        fields: JS_BROWSER_FIELDS,
        defaults: &[("url", "http://localhost:5173"), ("browser", "chrome")],
        debug_adapter: Some("js-debug"),
        ..ConfigType::simple("js-browser", "JavaScript Debug", JS_BROWSER_FIELDS).debug_only()
    },
    ConfigType {
        id: "junit",
        label: "JUnit",
        fields: JUNIT_FIELDS,
        defaults: &[("module", "."), ("testKind", "class")],
        debug_adapter: Some("java-debug"),
        owns_working_directory: true,
        ..ConfigType::simple("junit", "JUnit", JUNIT_FIELDS)
    },
    ConfigType {
        id: "dotnet-test",
        label: "dotnet test",
        fields: DOTNET_TEST_FIELDS,
        debug_adapter: Some("netcoredbg"),
        ..ConfigType::simple("dotnet-test", "dotnet test", DOTNET_TEST_FIELDS)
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
    TYPES.iter().find(|t| t.id == kind)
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
        // `setEnv` (types.ts flask): merged under the config's own env.
        for (key, value) in line.set_env {
            config.env.insert(key, value);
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
        assert_eq!(kind_label("go-test"), "Go Test");
    }

    #[test]
    fn wave12_kinds_register_with_ts_defaults_and_adapters() {
        // The wave-12 rows (debugger/remote.ts, browser.ts, junitType.ts,
        // dotnetTypes.ts): defaults, debug adapters and debugOnly verbatim.
        let expected: &[(&str, &str, Option<&str>, bool)] = &[
            ("remote-jvm", "Remote JVM Debug", Some("java-debug"), true),
            ("go-remote", "Go Remote", Some("delve"), true),
            ("python-remote", "Python Remote Debug (debugpy)", Some("debugpy"), true),
            ("python-debug-server", "Python Debug Server", Some("debugpy"), true),
            ("node-remote", "Attach to Node.js", Some("js-debug"), true),
            ("php-remote", "PHP Remote Debug (Xdebug)", Some("php-debug"), true),
            ("godot-attach", "Attach to Godot", Some("godot"), true),
            ("js-browser", "JavaScript Debug", Some("js-debug"), true),
            ("junit", "JUnit", Some("java-debug"), false),
            ("dotnet-test", "dotnet test", Some("netcoredbg"), false),
        ];
        for (id, label, adapter, debug_only) in expected {
            let t = type_for(id).unwrap_or_else(|| panic!("{id} missing from TYPES"));
            assert_eq!(t.label, *label, "{id} label");
            assert_eq!(t.debug_adapter, *adapter, "{id} adapter");
            assert_eq!(t.debug_only, *debug_only, "{id} debugOnly");
        }
        let jvm = type_for("remote-jvm").unwrap();
        assert_eq!(jvm.default_params().get("port").map(String::as_str), Some("5005"));
        let go = type_for("go-remote").unwrap();
        assert_eq!(go.default_params().get("port").map(String::as_str), Some("2345"));
        let node = type_for("node-remote").unwrap();
        assert_eq!(node.default_params().get("port").map(String::as_str), Some("9229"));
        let php = type_for("php-remote").unwrap();
        assert_eq!(php.default_params().get("port").map(String::as_str), Some("9003"));
        let godot = type_for("godot-attach").unwrap();
        assert_eq!(godot.default_params().get("port").map(String::as_str), Some("6006"));
        let browser = type_for("js-browser").unwrap();
        assert_eq!(browser.default_params().get("url").map(String::as_str), Some("http://localhost:5173"));
        let junit = type_for("junit").unwrap();
        assert_eq!(junit.default_params().get("testKind").map(String::as_str), Some("class"));
        // Remote kinds launch no process: no command line for any of them.
        for id in [
            "remote-jvm",
            "go-remote",
            "python-remote",
            "python-debug-server",
            "node-remote",
            "php-remote",
            "godot-attach",
            "js-browser",
        ] {
            assert!(type_for(id).unwrap().command_line(&BTreeMap::new()).is_none(), "{id} must have no command line");
        }
    }

    #[test]
    fn wave12_output_values_match_the_ts_hints() {
        // jdwpAgentArgs (remote.ts:54): attach on JDK 9+ listens with the `*:`
        // wildcard, listen names the host and suspends.
        let p = params(&[("mode", "attach"), ("host", "ignored"), ("port", "5005"), ("jdk", "9")]);
        assert_eq!(jdwp_agent_args(&p), "-agentlib:jdwp=transport=dt_socket,server=y,suspend=n,address=*:5005");
        let p = params(&[("mode", "listen"), ("host", "box"), ("port", "bad"), ("jdk", "5")]);
        assert_eq!(jdwp_agent_args(&p), "-agentlib:jdwp=transport=dt_socket,server=n,address=box:5005,suspend=y");
        let p = params(&[("mode", "attach"), ("jdk", "1.4")]);
        assert_eq!(jdwp_agent_args(&p), "-Xdebug -Xrunjdwp:transport=dt_socket,server=y,suspend=n,address=5005");
        // delveServerCommand / debugpyServerCommand / nodeInspectCommand /
        // xdebugCommand (remote.ts:121/:168/:271/:309).
        assert_eq!(
            delve_server_command(&BTreeMap::new()),
            "dlv debug --headless --listen=:2345 --api-version=2 --accept-multiclient"
        );
        assert_eq!(
            debugpy_server_command(&BTreeMap::new()),
            "python -m debugpy --listen 0.0.0.0:5678 --wait-for-client app.py"
        );
        let p = params(&[("port", "9229"), ("restart", "true")]);
        assert_eq!(node_inspect_command(&p), "nodemon --inspect=0.0.0.0:9229 app.js");
        assert_eq!(
            xdebug_command(&BTreeMap::new()),
            "php -dxdebug.mode=debug -dxdebug.start_with_request=yes -dxdebug.client_port=9003 script.php"
        );
        // debugpyConnectLine (remote.ts:201).
        assert_eq!(
            debugpy_connect_line(&params(&[("host", "localhost"), ("port", "5678")])),
            "import debugpy; debugpy.connect((\"localhost\", 5678)); debugpy.wait_for_client()"
        );
        // parsePort (remote.ts:24).
        assert_eq!(parse_port("5005"), Some(5005));
        assert_eq!(parse_port("0"), None);
        assert_eq!(parse_port("65536"), None);
        assert_eq!(parse_port("abc"), None);
    }

    #[test]
    fn junit_fields_share_the_testkind_key() {
        // className shows for class and method, each other field only its
        // own kind (visibleFor, junitType.ts:80).
        let class = params(&[("testKind", "class")]);
        let method = params(&[("testKind", "method")]);
        let package = params(&[("testKind", "package")]);
        let pattern = params(&[("testKind", "pattern")]);
        let junit = type_for("junit").unwrap();
        let visible = |p: &BTreeMap<String, String>| -> Vec<&str> {
            junit.fields.iter().filter(|f| f.is_visible(p)).map(|f| f.key).collect()
        };
        assert!(visible(&class).contains(&"className"));
        assert!(visible(&method).contains(&"className"));
        assert!(visible(&method).contains(&"methodName"));
        assert!(!visible(&class).contains(&"methodName"));
        assert!(visible(&package).contains(&"packageName"));
        assert!(visible(&pattern).contains(&"pattern"));
        // Defaults: className required under the class default.
        let p = junit.default_params();
        assert_eq!(missing_params("junit", &p), ["className"]);
    }

    #[test]
    fn cypress_command_line_per_testing_type() {
        let t = type_for("cypress").unwrap();
        let line =
            t.command_line(&params(&[("browser", "firefox"), ("spec", "a.ts"), ("options", "--headed")])).unwrap();
        assert_eq!(line.command, "npx");
        assert_eq!(line.args, ["cypress", "run", "--browser", "firefox", "--spec", "a.ts", "--headed"]);
        let line = t.command_line(&params(&[("testingType", "component"), ("packageDir", "e2e")])).unwrap();
        assert_eq!(line.args, ["cypress", "run", "--component"]);
        assert_eq!(line.cwd.as_deref(), Some("e2e"));
    }

    #[test]
    fn gradle_and_maven_command_lines() {
        let gradle = type_for("gradle").unwrap();
        // Wrapper default; tasks and arguments land after the command.
        let mut with_defaults = gradle.default_params();
        for (k, v) in [("tasks", "bootRun test"), ("arguments", "--info"), ("projectDir", "srv")] {
            with_defaults.insert(k.to_owned(), v.to_owned());
        }
        let line = gradle.command_line(&with_defaults).unwrap();
        assert_eq!(line.command, "gradlew");
        assert_eq!(line.args, ["bootRun", "test", "--info"]);
        assert_eq!(line.cwd.as_deref(), Some("srv"));
        // No wrapper: the plain binary, and a same-name executable path wins.
        let line = gradle.command_line(&params(&[("wrapper", "false")])).unwrap();
        assert_eq!(line.command, "gradle");
        let line = gradle.command_line(&params(&[("wrapper", "false"), ("executable", "/opt/bin/gradle")])).unwrap();
        assert_eq!(line.command, "/opt/bin/gradle");
        // A JVM-forking task carries the vmOptions inline (jvmTypes.ts:286).
        let line = gradle
            .command_line(&params(&[("tasks", "test"), ("vmOptions", "-Xmx1g"), ("activeProfiles", "dev")]))
            .unwrap();
        assert_eq!(line.args, ["test", "-Xmx1g"]);

        let maven = type_for("maven").unwrap();
        // spring-boot:run passes vmOptions/profiles as -D properties.
        let line = maven
            .command_line(&params(&[("tasks", "spring-boot:run"), ("vmOptions", "-Xmx2g"), ("activeProfiles", "prod")]))
            .unwrap();
        assert_eq!(line.command, "mvn");
        assert_eq!(
            line.args,
            ["spring-boot:run", "-Dspring-boot.run.jvmArguments=-Xmx2g", "-Dspring-boot.run.profiles=prod"]
        );
        // A surefire test goal forks via -DargLine.
        let line = maven.command_line(&params(&[("tasks", "test verify"), ("vmOptions", "-ea")])).unwrap();
        assert_eq!(line.args, ["test", "verify", "-DargLine=-ea"]);
        // A plain goal carries nothing.
        let line = maven.command_line(&params(&[("tasks", "package"), ("vmOptions", "-Xmx1g")])).unwrap();
        assert_eq!(line.args, ["package"]);
    }

    #[test]
    fn gradle_maven_forked_jvm_field_visibility() {
        let gradle = type_for("gradle").unwrap();
        let visible = |p: &BTreeMap<String, String>| {
            gradle.fields.iter().filter(|f| f.is_visible(p)).any(|f| f.key == "vmOptions")
        };
        assert!(!visible(&params(&[("tasks", "build")])));
        assert!(visible(&params(&[("tasks", "build :app:integrationTest")])));
        let maven = type_for("maven").unwrap();
        let maven_visible = |p: &BTreeMap<String, String>| {
            maven.fields.iter().filter(|f| f.is_visible(p)).any(|f| f.key == "vmOptions")
        };
        assert!(!maven_visible(&params(&[("tasks", "package")])));
        assert!(maven_visible(&params(&[("tasks", "verify")])));
    }

    #[test]
    fn godot_flutter_xcode_unreal_command_lines() {
        let godot = type_for("godot").unwrap();
        let line = godot
            .command_line(&params(&[
                ("scene", "res://main.tscn"),
                ("arguments", "--fullscreen"),
                ("projectDir", "game"),
            ]))
            .unwrap();
        assert_eq!(line.command, "godot");
        assert_eq!(line.args, ["--path", ".", "res://main.tscn", "--fullscreen"]);
        assert_eq!(line.cwd.as_deref(), Some("game"));

        let flutter = type_for("flutter").unwrap();
        let line = flutter
            .command_line(&params(&[
                ("entry", "lib/main.dart"),
                ("device", "chrome"),
                ("mode", "release"),
                ("flavor", "paid"),
            ]))
            .unwrap();
        assert_eq!(line.command, "flutter");
        assert_eq!(line.args, ["run", "-t", "lib/main.dart", "-d", "chrome", "--release", "--flavor=paid"]);

        let xcode = type_for("xcode").unwrap();
        // No container/scheme: no line at all.
        assert!(xcode.command_line(&params(&[])).is_none());
        let line = xcode
            .command_line(&params(&[("container", "App.xcworkspace"), ("scheme", "App"), ("configuration", "Release")]))
            .unwrap();
        assert_eq!(line.command, "xcodebuild");
        assert_eq!(line.args, ["-workspace", "App.xcworkspace", "-scheme", "App", "-configuration", "Release"]);

        let unreal = type_for("unreal").unwrap();
        let line = unreal.command_line(&params(&[("project", "Game.uproject"), ("arguments", "-game")])).unwrap();
        assert_eq!(line.command, "UnrealEditor.exe");
        assert_eq!(line.args, ["Game.uproject", "-game"]);
    }

    #[test]
    fn python_family_command_lines() {
        // python: script or -m module modes.
        let python = type_for("python").unwrap();
        let line =
            python.command_line(&params(&[("mode", "script"), ("script", "main.py"), ("args", "--flag")])).unwrap();
        assert_eq!(line.command, "python3");
        assert_eq!(line.args, ["main.py", "--flag"]);
        let line = python.command_line(&params(&[("mode", "module"), ("module", "http.server")])).unwrap();
        assert_eq!(line.args, ["-m", "http.server"]);

        let pytest = type_for("pytest").unwrap();
        let line = pytest
            .command_line(&params(&[
                ("target", "tests/"),
                ("options", "-k foo"),
                ("runnerArgs", "-p no:cacheprovider"),
            ]))
            .unwrap();
        assert_eq!(line.command, "pytest");
        assert_eq!(line.args, ["-p", "no:cacheprovider", "tests/", "-k", "foo"]);

        let unittest = type_for("unittest").unwrap();
        let line = unittest.command_line(&params(&[("target", "tests.test_x"), ("options", "-v")])).unwrap();
        assert_eq!(line.args, ["-m", "unittest", "tests.test_x", "-v"]);

        let doctest = type_for("doctest").unwrap();
        let line = doctest.command_line(&params(&[("target", "mod.py"), ("options", "-v")])).unwrap();
        assert_eq!(line.args, ["-m", "doctest", "-v", "mod.py"]);
    }

    #[test]
    fn python_family_field_visibility_and_missing() {
        let python = type_for("python").unwrap();
        // module mode hides script and shows module (types.ts:103).
        let module = params(&[("mode", "module")]);
        assert!(python.fields.iter().filter(|f| f.is_visible(&module)).any(|f| f.key == "module"));
        assert!(!python.fields.iter().filter(|f| f.is_visible(&module)).any(|f| f.key == "script"));
        // script mode requires script, module mode requires module instead.
        let p = params(&[("mode", "script")]);
        assert_eq!(missing_params("python", &p), ["script"]);
        let p = params(&[("mode", "module")]);
        assert_eq!(missing_params("python", &p), ["module"]);
    }

    #[test]
    fn django_flask_fastapi_celery_command_lines() {
        let django = type_for("django-test").unwrap();
        let line = django
            .command_line(&params(&[("target", "app"), ("settings", "conf.settings"), ("options", "--keepdb")]))
            .unwrap();
        assert_eq!(line.command, "python3");
        assert_eq!(line.args, ["manage.py", "test", "app", "--settings", "conf.settings", "--keepdb"]);

        let flask = type_for("flask").unwrap();
        let mut with_defaults = flask.default_params();
        for (k, v) in [("app", "app.py"), ("host", "0.0.0.0"), ("port", "5000")] {
            with_defaults.insert(k.to_owned(), v.to_owned());
        }
        let line = flask.command_line(&with_defaults).unwrap();
        assert_eq!(line.args, ["-m", "flask", "run", "--host", "0.0.0.0", "--port", "5000"]);
        assert_eq!(
            line.set_env,
            [("FLASK_APP".to_owned(), "app.py".to_owned()), ("FLASK_DEBUG".to_owned(), "1".to_owned())]
        );

        let fastapi = type_for("fastapi").unwrap();
        let line = fastapi.command_line(&params(&[("app", "main:app"), ("reload", "true")])).unwrap();
        assert_eq!(line.args, ["-m", "uvicorn", "main:app", "--reload"]);

        let celery = type_for("celery").unwrap();
        let line = celery.command_line(&params(&[("mode", "worker"), ("app", "myapp"), ("beat", "true")])).unwrap();
        assert_eq!(line.args, ["-m", "celery", "-A", "myapp", "worker", "-B"]);
        let line = celery
            .command_line(&params(&[
                ("mode", "call"),
                ("module", "tasks"),
                ("task", "add"),
                ("taskArgs", "[1,2]"),
                ("taskKwargs", "{}"),
            ]))
            .unwrap();
        assert_eq!(
            line.args,
            ["-m", "celery", "-A", "tasks", "call", "tasks.add", "--args", "[1,2]", "--kwargs", "{}"]
        );
    }

    #[test]
    fn ruby_family_command_lines() {
        let ruby = type_for("ruby").unwrap();
        let line =
            ruby.command_line(&params(&[("script", "bin/tool"), ("rubyArgs", "-w"), ("scriptArgs", "x y")])).unwrap();
        assert_eq!(line.command, "ruby");
        assert_eq!(line.args, ["-w", "bin/tool", "x", "y"]);

        let rspec = type_for("rspec").unwrap();
        let mut with_defaults = rspec.default_params();
        with_defaults.insert("target".to_owned(), "spec/".to_owned());
        with_defaults.insert("options".to_owned(), "--format doc".to_owned());
        let line = rspec.command_line(&with_defaults).unwrap();
        assert_eq!(line.command, "bundle");
        assert_eq!(line.args, ["exec", "rspec", "--format", "doc", "spec/"]);

        let rake = type_for("rake").unwrap();
        let line = rake.command_line(&params(&[("task", "db:migrate"), ("bundler", "false")])).unwrap();
        assert_eq!(line.command, "rake");
        assert_eq!(line.args, ["db:migrate"]);
    }

    #[test]
    fn phpunit_dotnet_go_command_lines() {
        let phpunit = type_for("phpunit").unwrap();
        let line = phpunit
            .command_line(&params(&[("configuration", "phpunit.xml"), ("filter", "Test"), ("target", "tests")]))
            .unwrap();
        assert_eq!(line.command, "vendor/bin/phpunit");
        assert_eq!(line.args, ["--configuration", "phpunit.xml", "--filter", "Test", "tests"]);

        let dotnet = type_for("dotnet").unwrap();
        let line = dotnet
            .command_line(&params(&[
                ("project", "App"),
                ("framework", "net9.0"),
                ("launchProfile", "http"),
                ("programArgs", "-v"),
            ]))
            .unwrap();
        assert_eq!(line.command, "dotnet");
        assert_eq!(
            line.args,
            ["run", "--project", "App", "--framework", "net9.0", "--launch-profile", "http", "--", "-v"]
        );
        let line = dotnet.command_line(&params(&[("watch", "true")])).unwrap();
        assert_eq!(line.args, ["watch", "--non-interactive", "run", "--project", "", "--no-launch-profile"]);

        let go = type_for("go").unwrap();
        let line = go
            .command_line(&params(&[("goKind", "build"), ("target", "./cmd/app"), ("toolArgs", "-tags foo")]))
            .unwrap();
        assert_eq!(line.command, "go");
        assert_eq!(line.args, ["build", "-tags", "foo", "./cmd/app"]);

        let gotest = type_for("go-test").unwrap();
        let line = gotest
            .command_line(&params(&[
                ("scope", "file"),
                ("target", "a_test.go|b_test.go"),
                ("pattern", "TestX"),
                ("programArgs", "-v"),
            ]))
            .unwrap();
        assert_eq!(line.args, ["test", "-run", "TestX", "a_test.go", "b_test.go", "-args", "-v"]);
    }

    #[test]
    fn jvm_application_spring_and_jar_command_lines() {
        let app = type_for("application").unwrap();
        let line = app
            .command_line(&params(&[("mainClass", "com.acme.Main"), ("vmOptions", "-Xmx1g"), ("programArgs", "--x=1")]))
            .unwrap();
        assert_eq!(line.command, "java");
        assert_eq!(line.args, ["-Xmx1g", "-cp", "${classpath}", "com.acme.Main", "--x=1"]);

        let spring = type_for("spring-boot").unwrap();
        let line = spring
            .command_line(&params(&[("mainClass", "com.acme.App"), ("activeProfiles", "dev"), ("jre", "/opt/jdk21")]))
            .unwrap();
        assert_eq!(line.command, "/opt/jdk21/bin/java");
        assert_eq!(line.args, ["-cp", "${classpath}", "com.acme.App", "--spring.profiles.active=dev"]);

        let jar = type_for("jar-application").unwrap();
        let line = jar.command_line(&params(&[("jarPath", "app.jar"), ("vmOptions", "-Xss2m")])).unwrap();
        assert_eq!(line.args, ["-Xss2m", "-jar", "app.jar"]);
    }

    #[test]
    fn with_params_merges_set_env_into_config_env() {
        let mut config = ide_run::RunConfig {
            id: "user:f".into(),
            name: "f".into(),
            kind: "flask".into(),
            command: String::new(),
            args: vec![],
            cwd: None,
            env: [("PATH".to_owned(), "/usr/bin".to_owned())].into_iter().collect(),
            detected: false,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        };
        let mut flask_params = type_for("flask").unwrap().default_params();
        for (k, v) in [("command", "python"), ("app", "wsgi.py")] {
            flask_params.insert(k.to_owned(), v.to_owned());
        }
        with_params(&mut config, flask_params, "flask");
        assert_eq!(config.command, "python");
        assert_eq!(config.args, ["-m", "flask", "run"]);
        assert_eq!(config.env.get("FLASK_APP").map(String::as_str), Some("wsgi.py"));
        assert_eq!(config.env.get("PATH").map(String::as_str), Some("/usr/bin"));
        assert_eq!(config.env.get("FLASK_DEBUG").map(String::as_str), Some("1"));
    }
}
