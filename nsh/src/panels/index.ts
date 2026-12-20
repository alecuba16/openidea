/**
 * Every ported panel, registered once.
 *
 * A panel module is independent: it reads the backend through `platform/ipc`,
 * owns its state and draws itself. Adding one is a line here plus its file.
 */
import { addPanel } from "./registry";
import { panel as bookmarks } from "./bookmarks";
import { panel as build } from "./build";
import { panel as compare } from "./compare";
import { panel as commit } from "./commit";
import { panel as coverage } from "./coverage";
import { panel as database } from "./database";
import { panel as databaseOutput } from "./databaseOutput";
import { panel as debug } from "./debug";
import { panel as documentation } from "./documentation";
import { panel as endpoints } from "./endpoints";
import { panel as duplicates } from "./duplicates";
import { panel as find } from "./find";
import { panel as flutterPropertyEditor } from "./flutterPropertyEditor";
import { panel as flutterWidgetPreview } from "./flutterWidgetPreview";
import { panel as agents } from "./agents";
import { panel as git } from "./git";
import { panel as gradle } from "./gradle";
import { panel as hierarchy } from "./hierarchy";
import { panel as inspection } from "./inspection";
import { panel as jupyterVariables } from "./jupyterVariables";
import { panel as maven } from "./maven";
import { panel as notebook } from "./notebook";
import { panel as nuget } from "./nuget";
import { panel as terminal } from "./terminal";
import { panel as plots } from "./plots";
import { panel as problems } from "./problems";
import { panel as project } from "./project";
import { panel as pythonConsole } from "./pythonConsole";
import { panel as pythonPackages } from "./pythonPackages";
import { panel as pullRequests } from "./pullRequests";
import { panel as remoteHost } from "./remoteHost";
import { panel as run } from "./run";
import { panel as sbt } from "./sbt";
import { panel as services } from "./services";
import { panel as structure } from "./structure";
import { panel as todo } from "./todo";
import { panel as unityProject } from "./unityProject";
import { panel as unitTests } from "./unitTests";
import { panel as usages } from "./usages";

addPanel(project);
addPanel(problems);
addPanel(terminal);
addPanel(git);
addPanel(find);
addPanel(agents);
addPanel(todo);
addPanel(usages);
addPanel(structure);
addPanel(bookmarks);
addPanel(run);
addPanel(services);
addPanel(build);
addPanel(pullRequests);
addPanel(coverage);
addPanel(database);
addPanel(databaseOutput);
addPanel(debug);
addPanel(compare);
addPanel(commit);
addPanel(hierarchy);
addPanel(inspection);
addPanel(notebook);
addPanel(documentation);
addPanel(endpoints);
addPanel(duplicates);
addPanel(maven);
addPanel(sbt);
addPanel(unityProject);
addPanel(gradle);
addPanel(plots);
addPanel(remoteHost);
addPanel(unitTests);
addPanel(pythonConsole);
addPanel(pythonPackages);
addPanel(nuget);
addPanel(flutterPropertyEditor);
addPanel(flutterWidgetPreview);
addPanel(jupyterVariables);

export { addPanel, panelFor, registeredPanels } from "./registry";
