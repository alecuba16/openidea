/**
 * The project's root path, alone on purpose: the workbench's status bar and
 * the panels both read it, and keeping the signal here keeps the import graph
 * free of the cycle `panels/project` → `editor/EditorArea` → `workbench/statusBar`
 * would otherwise close.
 */
import { signal } from "nsh";

export const projectRoot = signal<string | null>(null);
