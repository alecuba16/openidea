/**
 * What a tool-window panel is.
 *
 * A panel is one module per tool window, mounted by id. It owns its data and its
 * views; the shell owns stripes, docking, activation and persistence. That split
 * is why panels can be ported in parallel: no two panels touch the same file.
 *
 * ```tsx
 * // src/panels/project.tsx
 * import type { Panel } from "./types";
 * export const panel: Panel = {
 *   id: "project",
 *   render: () => <ProjectTree />,
 * };
 * ```
 *
 * Then register it once, in `src/panels/index.ts`:
 * ```ts
 * import { panel as project } from "./project";
 * export const panels = [project];
 * ```
 */
import type { JSX } from "nsh";

export type Panel = {
  /** The tool window id from `src/workbench/toolWindows.ts`. */
  id: string;
  /** The panel's content; drawn inside the tool window's island. */
  render: () => JSX.Element;
  /** Actions for the tool window's title row, right of the title. */
  header?: () => JSX.Element;
};

/** Commands the shell exposes to panels: the backend, and opening a file. */
export type OpenFile = (path: string) => void;
