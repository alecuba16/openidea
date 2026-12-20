/**
 * Tool-window icons, imported as assets so `nsh package` ships them: the
 * reference's own SVGs (`src/ui/expui/`), copied into `assets/icons/` under the
 * tool window's id. `Image`'s `tintColor` recolours them, so one file serves
 * the rest and the selected state.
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
import sbt from "../../assets/icons/sbt.svg";
import unityProject from "../../assets/icons/unityProject.svg";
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
  sbt,
  services,
  structure,
  terminal,
  todo,
  unitTests,
  unityProject,
};

/** The icon of a tool window, or `undefined` while it has none. */
export const iconFor = (id: string): ImageAsset | undefined => icons[id];
