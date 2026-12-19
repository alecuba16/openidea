/**
 * Every ported panel, registered once.
 *
 * A panel module is independent: it reads the backend through `platform/ipc`,
 * owns its state and draws itself. Adding one is a line here plus its file.
 */
// Each port registers its panel here:
// import { panel as project } from "./project";
// addPanel(project);

export { addPanel, panelFor, registeredPanels } from "./registry";
