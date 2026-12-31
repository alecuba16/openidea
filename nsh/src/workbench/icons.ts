/**
 * Icons, imported as assets so `nsh package` ships them: the reference's own
 * SVGs (`src/ui/expui/`, `src/ui/openidea/`), copied into `assets/icons/`.
 * `Image`'s `tintColor` recolours the monochrome ones, so one file serves the
 * rest and the selected state; file-type icons keep their own palette.
 */
import type { ImageAsset } from "nsh";
import duplicates from "../../assets/icons/duplicates.svg";
import inspection from "../../assets/icons/inspection.svg";
import remote_ports from "../../assets/icons/remote.ports.svg";
import compare from "../../assets/icons/compare.svg";
import databaseOutput from "../../assets/icons/databaseOutput.svg";
import documentation from "../../assets/icons/documentation.svg";
import githubIssues from "../../assets/icons/githubIssues.svg";
import logcat from "../../assets/icons/logcat.svg";
import remoteHost from "../../assets/icons/remoteHost.svg";
import githubActions from "../../assets/icons/githubActions.svg";
import jupyterVariables from "../../assets/icons/jupyterVariables.svg";
import nuget from "../../assets/icons/nuget.svg";
import pythonConsole from "../../assets/icons/pythonConsole.svg";
import pythonPackages from "../../assets/icons/pythonPackages.svg";
import flutter_widget_preview from "../../assets/icons/flutter-widget-preview.svg";
import flutter_property_editor from "../../assets/icons/flutter-property-editor.svg";
import flutter_deeplinks from "../../assets/icons/flutterDeepLinks.svg";
import flutter_devtools from "../../assets/icons/flutterDevTools.svg";
import flutter_extensions from "../../assets/icons/flutterExtensions.svg";
import flutter_inspector from "../../assets/icons/flutterInspector.svg";
import graphql from "../../assets/icons/graphql.svg";
import sbt from "../../assets/icons/sbt.svg";
import unityProject from "../../assets/icons/unityProject.svg";
import actualSize from "../../assets/icons/actual-size.svg";
import chessboard from "../../assets/icons/chessboard.svg";
import grid from "../../assets/icons/grid.svg";
import maximize from "../../assets/icons/maximize.svg";
import zoomIn from "../../assets/icons/zoom-in.svg";
import zoomOut from "../../assets/icons/zoom-out.svg";
import usages from "../../assets/icons/usages.svg";
import agents from "../../assets/icons/agents.svg";
import bookmarks from "../../assets/icons/bookmarks.svg";
import build from "../../assets/icons/build.svg";
import changes from "../../assets/icons/changes.svg";
import commit from "../../assets/icons/commit.svg";
import coverage from "../../assets/icons/coverage.svg";
import database from "../../assets/icons/database.svg";
import debug from "../../assets/icons/debug.svg";
import endpoints from "../../assets/icons/endpoints.svg";
import find from "../../assets/icons/find.svg";
import git from "../../assets/icons/git.svg";
import gradle from "../../assets/icons/gradle.svg";
import hierarchy from "../../assets/icons/hierarchy.svg";
import maven from "../../assets/icons/maven.svg";
import notebook from "../../assets/icons/notebook.svg";
import notifications from "../../assets/icons/notifications.svg";
import plots from "../../assets/icons/plots.svg";
import problems from "../../assets/icons/problems.svg";
import profiler from "../../assets/icons/profiler.svg";
import project from "../../assets/icons/project.svg";
import pullRequests from "../../assets/icons/pullRequests.svg";
import run from "../../assets/icons/run.svg";
import services from "../../assets/icons/services.svg";
import structure from "../../assets/icons/structure.svg";
import terminal from "../../assets/icons/terminal.svg";
import todo from "../../assets/icons/todo.svg";
import unitTests from "../../assets/icons/unitTests.svg";
import fileType_anyType from "../../assets/icons/fileType.code.svg";
import fileType_archive from "../../assets/icons/fileType.archive.svg";
import fileType_binary from "../../assets/icons/fileType.binary.svg";
import fileType_c from "../../assets/icons/fileType.c.svg";
import fileType_cargo from "../../assets/icons/fileType.cargo.svg";
import fileType_cargoLock from "../../assets/icons/fileType.cargoLock.svg";
import fileType_config from "../../assets/icons/fileType.config.svg";
import fileType_cpp from "../../assets/icons/fileType.cpp.svg";
import fileType_csharp from "../../assets/icons/fileType.csharp.svg";
import fileType_css from "../../assets/icons/fileType.css.svg";
import fileType_csv from "../../assets/icons/fileType.csv.svg";
import fileType_dart from "../../assets/icons/fileType.dart.svg";
import fileType_docker from "../../assets/icons/fileType.docker.svg";
import fileType_dotenv from "../../assets/icons/fileType.dotenv.svg";
import fileType_gitignore from "../../assets/icons/fileType.gitignore.svg";
import fileType_go from "../../assets/icons/fileType.go.svg";
import fileType_gradle from "../../assets/icons/fileType.gradle.svg";
import fileType_graphql from "../../assets/icons/fileType.graphql.svg";
import fileType_h from "../../assets/icons/fileType.h.svg";
import fileType_html from "../../assets/icons/fileType.html.svg";
import fileType_http from "../../assets/icons/fileType.http.svg";
import fileType_image from "../../assets/icons/fileType.image.svg";
import fileType_java from "../../assets/icons/fileType.java.svg";
import fileType_js from "../../assets/icons/fileType.js.svg";
import fileType_json from "../../assets/icons/fileType.json.svg";
import fileType_jupyter from "../../assets/icons/fileType.jupyter.svg";
import fileType_kotlin from "../../assets/icons/fileType.kotlin.svg";
import fileType_kts from "../../assets/icons/fileType.kts.svg";
import fileType_license from "../../assets/icons/fileType.license.svg";
import fileType_lock from "../../assets/icons/fileType.lock.svg";
import fileType_log from "../../assets/icons/fileType.log.svg";
import fileType_lua from "../../assets/icons/fileType.lua.svg";
import fileType_makefile from "../../assets/icons/fileType.makefile.svg";
import fileType_md from "../../assets/icons/fileType.md.svg";
import fileType_npm from "../../assets/icons/fileType.npm.svg";
import fileType_patch from "../../assets/icons/fileType.patch.svg";
import fileType_php from "../../assets/icons/fileType.php.svg";
import fileType_pipenv from "../../assets/icons/fileType.pipenv.svg";
import fileType_properties from "../../assets/icons/fileType.properties.svg";
import fileType_proto from "../../assets/icons/fileType.proto.svg";
import fileType_pyproject from "../../assets/icons/fileType.pyproject.svg";
import fileType_python from "../../assets/icons/fileType.python.svg";
import fileType_readme from "../../assets/icons/fileType.readme.svg";
import fileType_requirements from "../../assets/icons/fileType.requirements.svg";
import fileType_ruby from "../../assets/icons/fileType.ruby.svg";
import fileType_rust from "../../assets/icons/fileType.rust.svg";
import fileType_scala from "../../assets/icons/fileType.scala.svg";
import fileType_shell from "../../assets/icons/fileType.shell.svg";
import fileType_sql from "../../assets/icons/fileType.sql.svg";
import fileType_swift from "../../assets/icons/fileType.swift.svg";
import fileType_text from "../../assets/icons/fileType.text.svg";
import fileType_toml from "../../assets/icons/fileType.toml.svg";
import fileType_ts from "../../assets/icons/fileType.ts.svg";
import fileType_tsx from "../../assets/icons/fileType.tsx.svg";
import fileType_unknown from "../../assets/icons/fileType.unknown.svg";
import fileType_xml from "../../assets/icons/fileType.xml.svg";
import fileType_yaml from "../../assets/icons/fileType.yaml.svg";
import folder from "../../assets/icons/folder.svg";
import action_run from "../../assets/icons/action.run.svg";
import action_debug from "../../assets/icons/action.debug.svg";
import action_rerun from "../../assets/icons/action.rerun.svg";
import action_stop from "../../assets/icons/action.stop.svg";
import branch from "../../assets/icons/branch.svg";
import vcsIncoming from "../../assets/icons/vcsIncoming.svg";
import vcsOutgoing from "../../assets/icons/vcsOutgoing.svg";
import close from "../../assets/icons/close.svg";
import pin from "../../assets/icons/pin.svg";
import copy from "../../assets/icons/copy.svg";
import download from "../../assets/icons/download.svg";
import diff from "../../assets/icons/diff.svg";
import cherryPick from "../../assets/icons/cherryPick.svg";
import eye from "../../assets/icons/eye.svg";
import edit from "../../assets/icons/edit.svg";
import error from "../../assets/icons/error.svg";
import external_link from "../../assets/icons/external-link.svg";
import history from "../../assets/icons/history.svg";
import info from "../../assets/icons/info.svg";
import mainMenu from "../../assets/icons/mainMenu.svg";
import moreHorizontal from "../../assets/icons/moreHorizontal.svg";
import arrowLeft from "../../assets/icons/arrow-left.svg";
import arrowRight from "../../assets/icons/arrow-right.svg";
import arrowUp from "../../assets/icons/arrow-up.svg";
import arrowDown from "../../assets/icons/arrow-down.svg";
import rerunAutomatically from "../../assets/icons/rerun-automatically.svg";
import chevronDown from "../../assets/icons/chevronDown.svg";
import plus from "../../assets/icons/plus.svg";
import refresh from "../../assets/icons/refresh.svg";
import search from "../../assets/icons/search.svg";
import settings from "../../assets/icons/settings.svg";
import trash from "../../assets/icons/trash.svg";
import warning from "../../assets/icons/warning.svg";

const icons: Record<string, ImageAsset> = {
  duplicates,
  inspection,
  "remote.ports": remote_ports,
  compare,
  databaseOutput,
  documentation,
  githubIssues,
  logcat,
  remoteHost,
  usages,
  agents,
  bookmarks,
  build,
  changes,
  commit,
  coverage,
  database,
  debug,
  endpoints,
  find,
  git,
  gradle,
  hierarchy,
  maven,
  notebook,
  notifications,
  plots,
  problems,
  profiler,
  project,
  pullRequests,
  run,
  githubActions,
  jupyterVariables,
  nuget,
  pythonConsole,
  pythonPackages,
  "flutter-widget-preview": flutter_widget_preview,
  "flutter-property-editor": flutter_property_editor,
  "flutter-deep-links": flutter_deeplinks,
  "flutter-devtools": flutter_devtools,
  "flutter-devtools-extensions": flutter_extensions,
  "flutter-inspector": flutter_inspector,
  graphql,
  sbt,
  services,
  structure,
  terminal,
  todo,
  unitTests,
  unityProject,
  // Actions, keyed by the reference's `IconName`s; the run family is the
  // `run/` set, distinct from the stripe's tool-window glyphs.
  "action.run": action_run,
  "action.debug": action_debug,
  "action.rerun": action_rerun,
  "action.stop": action_stop,
  branch,
  vcsIncoming,
  vcsOutgoing,
  close,
  pin,
  copy,
  download,
  diff,
  "cherry-pick": cherryPick,
  eye,
  edit,
  error,
  "external-link": external_link,
  history,
  info,
  "main-menu": mainMenu,
  moreHorizontal,
  "arrow-left": arrowLeft,
  "arrow-right": arrowRight,
  "arrow-up": arrowUp,
  "arrow-down": arrowDown,
  "rerun-automatically": rerunAutomatically,
  chevronDown,
  plus,
  refresh,
  search,
  settings,
  trash,
  warning,
  folder,
  "actual-size": actualSize,
  chessboard,
  grid,
  maximize,
  "zoom-in": zoomIn,
  "zoom-out": zoomOut,
};

/** The icon of a tool window or action, or `undefined` while it has none. */
export const iconFor = (id: string): ImageAsset | undefined => icons[id];

/** Every registered id, so a test can hold the map to its assets. */
export const iconIds = (): string[] => Object.keys(icons);

/** Icons of file names, as the reference's `fileIconName` resolves them. */
const fileIcons: Record<string, ImageAsset> = {
  unknown: fileType_unknown,
  text: fileType_text,
  code: fileType_anyType,
  json: fileType_json,
  md: fileType_md,
  yaml: fileType_yaml,
  toml: fileType_toml,
  ts: fileType_ts,
  tsx: fileType_tsx,
  js: fileType_js,
  rust: fileType_rust,
  python: fileType_python,
  html: fileType_html,
  css: fileType_css,
  xml: fileType_xml,
  shell: fileType_shell,
  sql: fileType_sql,
  go: fileType_go,
  java: fileType_java,
  kotlin: fileType_kotlin,
  kts: fileType_kts,
  c: fileType_c,
  cpp: fileType_cpp,
  h: fileType_h,
  csharp: fileType_csharp,
  swift: fileType_swift,
  php: fileType_php,
  scala: fileType_scala,
  ruby: fileType_ruby,
  lua: fileType_lua,
  dart: fileType_dart,
  gradle: fileType_gradle,
  docker: fileType_docker,
  npm: fileType_npm,
  cargo: fileType_cargo,
  cargoLock: fileType_cargoLock,
  pyproject: fileType_pyproject,
  gitignore: fileType_gitignore,
  readme: fileType_readme,
  config: fileType_config,
  lock: fileType_lock,
  license: fileType_license,
  log: fileType_log,
  image: fileType_image,
  archive: fileType_archive,
  binary: fileType_binary,
  patch: fileType_patch,
  properties: fileType_properties,
  csv: fileType_csv,
  dotenv: fileType_dotenv,
  http: fileType_http,
  graphql: fileType_graphql,
  proto: fileType_proto,
  makefile: fileType_makefile,
  requirements: fileType_requirements,
  pipenv: fileType_pipenv,
  jupyter: fileType_jupyter,
};

/** File names whose icon the reference picks before the extension's. */
const fileNames: Record<string, keyof typeof fileIcons> = {
  "package.json": "npm",
  "cargo.toml": "cargo",
  "cargo.lock": "cargoLock",
  "pyproject.toml": "pyproject",
  pipfile: "pipenv",
  "requirements.txt": "requirements",
  dockerfile: "docker",
  makefile: "makefile",
  "cmakelists.txt": "makefile",
  ".gitignore": "gitignore",
  ".gitattributes": "gitignore",
  ".gitmodules": "gitignore",
  ".dockerignore": "gitignore",
  ".env": "dotenv",
  readme: "readme",
  "readme.txt": "readme",
  license: "license",
  "license.md": "license",
  "license.txt": "license",
  copying: "license",
  "gradle-wrapper.properties": "gradle",
  "tsconfig.json": "config",
  "jsconfig.json": "config",
  ".editorconfig": "config",
  justfile: "config",
  procfile: "config",
};

/** Extensions (lower case, without the dot) with their icon. */
const extIcons: Record<string, keyof typeof fileIcons> = {
  ts: "ts",
  mts: "ts",
  cts: "ts",
  tsx: "tsx",
  js: "js",
  mjs: "js",
  cjs: "js",
  jsx: "js",
  json: "json",
  jsonc: "json",
  md: "md",
  mdx: "md",
  markdown: "md",
  yaml: "yaml",
  yml: "yaml",
  toml: "toml",
  rs: "rust",
  py: "python",
  pyi: "python",
  pyw: "python",
  html: "html",
  htm: "html",
  css: "css",
  scss: "css",
  less: "css",
  xml: "xml",
  plist: "xml",
  sh: "shell",
  bash: "shell",
  zsh: "shell",
  sql: "sql",
  go: "go",
  java: "java",
  kt: "kotlin",
  kts: "kts",
  c: "c",
  cpp: "cpp",
  cc: "cpp",
  h: "h",
  hpp: "h",
  cs: "csharp",
  swift: "swift",
  php: "php",
  scala: "scala",
  sc: "scala",
  rb: "ruby",
  rake: "ruby",
  lua: "lua",
  dart: "dart",
  gradle: "gradle",
  ipynb: "jupyter",
  graphql: "graphql",
  gql: "graphql",
  proto: "proto",
  png: "image",
  jpg: "image",
  jpeg: "image",
  gif: "image",
  svg: "image",
  webp: "image",
  ico: "image",
  zip: "archive",
  tar: "archive",
  gz: "archive",
  tgz: "archive",
  "7z": "archive",
  rar: "archive",
  jar: "archive",
  bin: "binary",
  dat: "binary",
  so: "binary",
  dll: "binary",
  wasm: "binary",
  log: "log",
  txt: "text",
  csv: "csv",
  properties: "properties",
  env: "dotenv",
  http: "http",
  rest: "http",
  patch: "patch",
  diff: "patch",
  lock: "lock",
};

/** The icon of a file name, the reference's generic ones as fallbacks. */
export function fileIconFor(fileName: string): ImageAsset {
  const lower = fileName.toLowerCase();
  const named = fileNames[lower];
  if (named) return fileIcons[named];
  const dot = lower.lastIndexOf(".");
  if (dot > 0) {
    const ext = lower.slice(dot + 1);
    const icon = extIcons[ext];
    if (icon) return fileIcons[icon];
  }
  return dot > 0 ? fileIcons.code : fileIcons.text;
}

/** The folder icon the Project tree's directory rows draw. */
export const folderIcon = (): ImageAsset => folder;
