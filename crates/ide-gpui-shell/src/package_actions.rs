//! The package-manager dependency actions (BL35): npm.install, the Go
//! module operations, SwiftPM, CocoaPods, Dart/Flutter pub and builds,
//! Xcode clean/regenerate, PHP Composer. Every one is TS's
//! `startRun(config)` on a transient `RunConfig` whose command a
//! package manager CLI supplies — the port's run pane starts the same
//! shape (`run_temporary`), so the arms are live: the shell resolves
//! the manifest near the active file (or the project root) through the
//! host's fs ops and hands the config to the Run pane.
//!
//! The TS menu groups that carry these rows (`go.modules`,
//! `swift.packages`, `cocoapods`, `xcode.clean`, goActions.ts:112,
//! swiftpmActions.ts:93, cocoapodsActions.ts:253, xcodeClean.ts:142)
//! and the `dart.pubspec` editor banner (pubspec.ts:170) are not
//! action ids: the port has no menu-group registry or editor-banner
//! surface for them, their ids land hidden-inert at the registration
//! site (actions/mod.rs), the actions themselves stay reachable
//! through their own ids.

use ide_run::RunConfig;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// `npmInstallConfig` (npmInstall.ts:255): `<pm> install` in `dir`.
pub fn npm_install_config(dir: &Path, pm: &str) -> RunConfig {
    RunConfig {
        id: format!("npm:install:{}", dir.display()),
        name: format!("{pm} install"),
        kind: "npm".into(),
        command: pm.into(),
        args: vec!["install".into()],
        cwd: Some(dir.into()),
        env: BTreeMap::new(),
        detected: true,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// `dotnet add package` (dotnet/store.ts:317 changePackage's add arm):
/// `dotnet add <file> package <id> [--version v]` on the project file,
/// TS installTrx's TrxReport add (store.ts:411).
pub fn dotnet_add_package_config(file: &Path, id: &str, version: Option<&str>) -> RunConfig {
    let mut args = vec!["add".to_owned(), file.to_string_lossy().into_owned(), "package".to_owned(), id.to_owned()];
    if let Some(version) = version.filter(|v| !v.is_empty()) {
        args.push("--version".to_owned());
        args.push(version.to_owned());
    }
    RunConfig {
        id: format!("dotnet:{}:package:{id}", file.display()),
        name: format!("dotnet add package {id}"),
        kind: "dotnet".into(),
        command: "dotnet".into(),
        args,
        cwd: file.parent().map(|p| p.to_path_buf().into()),
        env: BTreeMap::new(),
        detected: true,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// `goModuleCommand` (goActions.ts:22): `go mod tidy|download` for a
/// `go.mod`, `go work sync|use` for a `go.work`. `use` takes the
/// module directory after `--` (goActions.ts:27).
pub fn go_module_config(operation: &str, path: &Path, directory: Option<&str>) -> Option<RunConfig> {
    let module = matches!(operation, "tidy" | "download");
    let name = path.file_name()?.to_str()?;
    if name != (if module { "go.mod" } else { "go.work" }) {
        return None;
    }
    let directory = directory.map(str::trim).filter(|d| !d.is_empty());
    if operation == "use" && directory.is_none() {
        return None;
    }
    let dir = path.parent()?;
    let mut args = vec![(if module { "mod" } else { "work" }).into(), operation.into()];
    if let Some(directory) = directory {
        args.push("--".into());
        args.push(directory.into());
    }
    Some(RunConfig {
        id: format!("go:{operation}:{}", path.display()),
        name: format!("go {} {operation}", if module { "mod" } else { "work" }),
        kind: "go".into(),
        command: "go".into(),
        args,
        cwd: Some(dir.into()),
        env: BTreeMap::new(),
        detected: true,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    })
}

/// `swiftPackageCommand` (swiftpmActions.ts:15): `swift package
/// resolve|update` in the folder of a `Package.swift`.
pub fn swift_package_config(operation: &str, path: &Path) -> Option<RunConfig> {
    if path.file_name()?.to_str()? != "Package.swift" {
        return None;
    }
    let dir = path.parent()?;
    Some(RunConfig {
        id: format!("swiftpm:{operation}:{}", path.display()),
        name: format!("swift package {operation}"),
        kind: "swiftpm".into(),
        command: "swift".into(),
        args: vec!["package".into(), operation.into()],
        cwd: Some(dir.into()),
        env: BTreeMap::new(),
        detected: true,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    })
}

/// `podCommand` (cocoapodsActions.ts:34): `pod install|update` with the
/// located `pod` binary, in the Podfile's folder.
pub fn pod_config(operation: &str, podfile: &Path, pod: &str) -> Option<RunConfig> {
    if podfile.file_name()?.to_str()? != "Podfile" {
        return None;
    }
    let dir = podfile.parent()?;
    Some(RunConfig {
        id: format!("cocoapods:{operation}:{}", podfile.display()),
        name: format!("pod {operation}"),
        kind: "cocoapods".into(),
        command: pod.into(),
        args: vec![operation.into()],
        cwd: Some(dir.into()),
        env: BTreeMap::new(),
        detected: true,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    })
}

/// `composerInstallConfig` (composerInstall.ts:45): `composer install`
/// in the Composer project's root.
pub fn composer_install_config(root: &Path) -> RunConfig {
    RunConfig {
        id: format!("composer:install:{}", root.display()),
        name: "composer install".into(),
        kind: "composer".into(),
        command: "composer".into(),
        args: vec!["install".into()],
        cwd: Some(root.into()),
        env: BTreeMap::new(),
        detected: true,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// `dartCommandConfig` (pubspec.ts:75): `dart`/`flutter` with `args` in
/// `dir`. The PUB operations and `doctor` (PUB, pubspec.ts:103) and the
/// flutter builds (flutterBuild.ts:23-27) all go through it.
pub fn dart_command_config(dir: &Path, flutter: bool, args: &[&str]) -> RunConfig {
    let command = if flutter { "flutter" } else { "dart" };
    RunConfig {
        id: format!("dart:{}:{}", args.join(" "), dir.display()),
        name: [command, &args.join(" ")].join(" "),
        kind: "dart-command".into(),
        command: command.into(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        cwd: Some(dir.into()),
        env: BTreeMap::new(),
        detected: true,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// `commandConfig` for the Flutter open rows (flutterBuild.ts:120) and
/// the `flutter build ios --config-only` pre-step (flutterBuild.ts:106):
/// any command, the dart-command kind.
pub fn flutter_command_config(dir: &Path, command: &str, args: &[&str], name: &str) -> RunConfig {
    RunConfig {
        id: format!("dart:{}:{}", args.join(" "), dir.display()),
        name: name.into(),
        kind: "dart-command".into(),
        command: command.into(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        cwd: Some(dir.into()),
        env: BTreeMap::new(),
        detected: true,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// `cleanConfig` (xcodeClean.ts:41): the `xcode-clean` kind run of an
/// `xcode` configuration — the host's prepare fills in
/// `xcodebuild … clean` from its params (ide-run xcode_clean.rs).
pub fn xcode_clean_config(config: &RunConfig) -> RunConfig {
    let container = config.extras.params.get("container").cloned().unwrap_or_default();
    let scheme = config.extras.params.get("scheme").cloned().unwrap_or_default();
    RunConfig {
        id: format!("xcode:clean:{container}:{scheme}"),
        name: config.name.clone(),
        kind: ide_run::xcode_clean::KIND.into(),
        command: config.command.clone(),
        args: Vec::new(),
        cwd: config.cwd.clone(),
        env: BTreeMap::new(),
        detected: true,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: config.extras.clone(),
    }
}

/// `xcodeConfigFor` (xcodeClean.ts:23): the selected `xcode`
/// configuration, else the first, matched by container basename when
/// `arg_container` names one.
pub fn xcode_target_config(
    configs: &[RunConfig],
    selected_id: Option<&str>,
    arg_container: Option<&str>,
) -> Option<RunConfig> {
    let xcode: Vec<&RunConfig> = configs
        .iter()
        .filter(|c| {
            c.kind == "xcode"
                && arg_container
                    .map(|a| c.extras.params.get("container").map(String::as_str) == Some(a))
                    .unwrap_or(true)
        })
        .collect();
    xcode.iter().find(|c| Some(c.id.as_str()) == selected_id).or_else(|| xcode.first()).map(|c| (*c).clone())
}

/// `commandConfig` of xcodeFiles.ts:26: the regenerate run of
/// `regenerateCommand` (xcodeFiles.ts:29) — `xcodegen generate`, or
/// `tuist generate --no-open`.
pub fn xcode_regenerate_config(dir: &Path, tool: &str) -> RunConfig {
    let command = if tool == "tuist" { "tuist" } else { "xcodegen" };
    let args: Vec<&str> = if tool == "tuist" { vec!["generate", "--no-open"] } else { vec!["generate"] };
    let name = [command, &args.join(" ")].join(" ");
    flutter_command_config(dir, command, &args, &name)
}

/// `pythonInstallConfig` (installDependencies.ts:53): the pip/uv/
/// Poetry/PDM/pipenv install of the manifest at `path`. `files` are the
/// manifest folder's entries, `pyproject` its text, `python` the
/// interpreter the host resolved (sdk_python_effective), `pip` whether
/// its folder holds a pip binary (pythonTarget, installDependencies.ts:110).
/// `None`: a tools-only `pyproject.toml` (Nothing to install).
pub fn python_install_config(
    path: &Path,
    files: &[String],
    pyproject: Option<&str>,
    python: &str,
    pip: bool,
) -> Option<RunConfig> {
    let dir = path.parent()?;
    let name = path.file_name()?.to_str()?;
    let run = |kind: &str, command: &str, args: Vec<String>, label: String| -> RunConfig {
        RunConfig {
            id: format!("python:install:{}", path.display()),
            name: label,
            kind: kind.into(),
            command: command.into(),
            args,
            cwd: Some(dir.into()),
            env: BTreeMap::new(),
            detected: true,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        }
    };
    // uv, Poetry and PDM keep their own environments (a `python` kind
    // would swap them for the interpreter).
    let tool = |command: &str, args: Vec<&str>| {
        let label = [command, &args.join(" ")].join(" ");
        run("shell", command, args.into_iter().map(Into::into).collect(), label)
    };
    let pip_args =
        |rest: Vec<&str>| -> Vec<String> { ["-m", "pip", "install"].into_iter().chain(rest).map(Into::into).collect() };
    let pip_label = |args: &[&str]| ["pip install", &args.join(" ")].join(" ");
    let pip = move |rest: Vec<&str>| {
        if pip {
            let label = pip_label(&rest);
            run("python", python, pip_args(rest), label)
        } else {
            let mut uv = vec!["pip", "install", "--python", python];
            uv.extend(rest);
            let label = ["uv", &uv.join(" ")].join(" ");
            run("shell", "uv", uv.into_iter().map(Into::into).collect(), label)
        }
    };
    match name {
        "Pipfile" => return Some(tool("pipenv", vec!["install"])),
        "pyproject.toml" => {}
        other => return Some(pip(vec!["-r", other])),
    }
    let has = |file: &str| files.iter().any(|f| f == file);
    if has("uv.lock") {
        return Some(tool("uv", vec!["sync"]));
    }
    if has("poetry.lock") {
        return Some(tool("poetry", vec!["install"]));
    }
    if has("pdm.lock") {
        return Some(tool("pdm", vec!["install"]));
    }
    let table = |t: &str| pyproject.is_some_and(|p| p.lines().any(|l| l.trim_start().starts_with(&format!("[{t}"))));
    if table("tool.poetry") {
        return Some(tool("poetry", vec!["install"]));
    }
    if table("tool.pdm") {
        return Some(tool("pdm", vec!["install"]));
    }
    if table("tool.uv") {
        return Some(tool("uv", vec!["sync"]));
    }
    // Installs the project and its dependencies into the interpreter; a
    // tools-only `pyproject.toml` has none.
    table("project").then(|| pip(vec!["-e", "."]))
}

/// `flutterPackage` (flutterBuild.ts:41): the selected Flutter
/// configuration's working directory, the first one's otherwise, the
/// root when none exists.
pub fn flutter_package_dir(configs: &[RunConfig], selected_id: Option<&str>, root: &Path) -> PathBuf {
    let flutter: Vec<&RunConfig> = configs.iter().filter(|c| c.kind == "flutter").collect();
    let config = flutter.iter().find(|c| Some(c.id.as_str()) == selected_id).or_else(|| flutter.first());
    let cwd = config.and_then(|c| c.cwd.as_deref()).map(PathBuf::from);
    match cwd {
        Some(cwd) if cwd.is_absolute() => cwd,
        Some(cwd) => root.join(cwd),
        None => root.to_path_buf(),
    }
}

/// The Runner containers `flutter.xcode.open` picks between
/// (XCODE_PROJECTS, flutterBuild.ts:33).
pub const FLUTTER_XCODE_PROJECTS: [&str; 4] =
    ["ios/Runner.xcworkspace", "ios/Runner.xcodeproj", "macos/Runner.xcworkspace", "macos/Runner.xcodeproj"];

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> RunConfig {
        RunConfig {
            id: "x:1".into(),
            name: "n".into(),
            kind: "xcode".into(),
            command: "xcodebuild".into(),
            args: vec![],
            cwd: None,
            env: BTreeMap::new(),
            detected: true,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        }
    }

    #[test]
    fn dotnet_add_package_config_carries_the_add_args() {
        // store.ts:317 changePackage's add arm: `dotnet add <file> package id`.
        let config =
            dotnet_add_package_config(Path::new("/p/Tests.csproj"), "Microsoft.Testing.Extensions.TrxReport", None);
        assert_eq!(config.command, "dotnet");
        assert_eq!(
            config.args,
            vec![
                "add".to_string(),
                "/p/Tests.csproj".to_string(),
                "package".to_string(),
                "Microsoft.Testing.Extensions.TrxReport".to_string()
            ]
        );
        assert_eq!(config.cwd.as_deref(), Some(Path::new("/p")));
        // A version appends --version v (changePackage's pinned add).
        let pinned = dotnet_add_package_config(Path::new("/p/T.csproj"), "Serilog", Some("4.0.0"));
        assert_eq!(pinned.args.last().unwrap(), "4.0.0");
        assert!(pinned.args.contains(&"--version".to_string()));
    }

    #[test]
    fn go_module_config_builds_mod_and_work() {
        let tidy = go_module_config("tidy", Path::new("/p/go.mod"), None).unwrap();
        assert_eq!((tidy.command.as_str(), tidy.args), ("go", vec!["mod".to_string(), "tidy".to_string()]));
        let sync = go_module_config("sync", Path::new("/p/go.work"), None).unwrap();
        assert_eq!(sync.args, vec!["work".to_string(), "sync".to_string()]);
        // use needs the directory (goActions.ts:71's guard).
        assert!(go_module_config("use", Path::new("/p/go.work"), Some(" ")).is_none());
        let r#use = go_module_config("use", Path::new("/p/go.work"), Some("./a")).unwrap();
        assert_eq!(r#use.args, vec!["work".to_string(), "use".to_string(), "--".to_string(), "./a".to_string()]);
        // mod operations reject a go.work path and the other way round.
        assert!(go_module_config("tidy", Path::new("/p/go.work"), None).is_none());
        assert!(go_module_config("sync", Path::new("/p/go.mod"), None).is_none());
    }

    #[test]
    fn swift_and_pod_configs_guard_their_manifests() {
        let resolve = swift_package_config("resolve", Path::new("/p/Package.swift")).unwrap();
        assert_eq!(resolve.name, "swift package resolve");
        assert_eq!(resolve.cwd.as_deref(), Some(Path::new("/p")));
        assert!(swift_package_config("resolve", Path::new("/p/Podfile")).is_none());
        let install = pod_config("install", Path::new("/p/Podfile"), "/opt/bin/pod").unwrap();
        assert_eq!((install.command.as_str(), install.args), ("/opt/bin/pod", vec!["install".to_string()]));
        assert!(pod_config("update", Path::new("/p/Package.swift"), "pod").is_none());
    }

    #[test]
    fn dart_config_names_flutter_commands() {
        let doctor = dart_command_config(Path::new("/p"), true, &["doctor"]);
        assert_eq!((doctor.command.as_str(), doctor.name.as_str()), ("flutter", "flutter doctor"));
        let pubget = dart_command_config(Path::new("/p"), false, &["pub", "get"]);
        assert_eq!((pubget.command.as_str(), pubget.name.as_str()), ("dart", "dart pub get"));
    }

    #[test]
    fn xcode_target_picks_selected_else_first() {
        let mut a = base();
        a.id = "x:a".into();
        a.extras.params.insert("container".into(), "A.xcodeproj".into());
        let mut b = base();
        b.id = "x:b".into();
        b.extras.params.insert("container".into(), "B.xcodeproj".into());
        let configs = vec![a.clone(), b.clone()];
        assert_eq!(xcode_target_config(&configs, Some("x:b"), None).unwrap().id, "x:b");
        assert_eq!(xcode_target_config(&configs, None, None).unwrap().id, "x:a");
        assert_eq!(xcode_target_config(&configs, None, Some("B.xcodeproj")).unwrap().id, "x:b");
        let mut other = base();
        other.kind = "npm".into();
        assert!(xcode_target_config(&[other], None, None).is_none());
        let clean = xcode_clean_config(&a);
        assert_eq!((clean.kind.as_str(), clean.id.as_str()), ("xcode-clean", "xcode:clean:A.xcodeproj:"));
    }

    #[test]
    fn python_install_config_picks_the_manifest_tool() {
        let has_lock = vec!["uv.lock".to_string()];
        let cfg = python_install_config(Path::new("/p/pyproject.toml"), &has_lock, None, "python3", true).unwrap();
        assert_eq!((cfg.command.as_str(), cfg.args), ("uv", vec!["sync".to_string()]));
        let req = python_install_config(Path::new("/p/requirements.txt"), &[], None, "python3", true).unwrap();
        assert_eq!(
            (req.command.as_str(), req.args),
            (
                "python3",
                vec![
                    "-m".to_string(),
                    "pip".to_string(),
                    "install".to_string(),
                    "-r".to_string(),
                    "requirements.txt".to_string()
                ]
            )
        );
        // A pip-less interpreter installs through uv (installDependencies.ts:77).
        let uv = python_install_config(Path::new("/p/requirements.txt"), &[], None, "python3", false).unwrap();
        assert_eq!((uv.command.as_str(), uv.args[0].as_str()), ("uv", "pip"));
        // A tools-only pyproject.toml has nothing to install.
        let none = python_install_config(Path::new("/p/pyproject.toml"), &[], Some("[tool.ruff]"), "python3", true);
        assert!(none.is_none());
        let proj =
            python_install_config(Path::new("/p/pyproject.toml"), &[], Some("[project]\nname='x'"), "python3", true)
                .unwrap();
        assert_eq!(proj.args.last().unwrap(), ".");
        let pipfile = python_install_config(Path::new("/p/Pipfile"), &[], None, "python3", true).unwrap();
        assert_eq!(pipfile.command, "pipenv");
    }

    #[test]
    fn flutter_package_dir_follows_the_selected_config() {
        let mut a = base();
        a.kind = "flutter".into();
        a.id = "f:a".into();
        a.cwd = Some("packages/app".into());
        assert_eq!(flutter_package_dir(&[a], None, Path::new("/root")), PathBuf::from("/root/packages/app"));
        assert_eq!(flutter_package_dir(&[], None, Path::new("/root")), PathBuf::from("/root"));
    }
}
