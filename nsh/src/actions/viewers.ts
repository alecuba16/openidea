/**
 * The image viewer's actions, the reference's ids from
 * `features/viewers/index.ts` (`image.zoomIn`, ... `image.toggleGrid`):
 * each runs on the viewer of the focused image tab, the way the reference's
 * `viewerState.active` targets its focused viewer.
 *
 * Left unregistered, because nothing real can run them here:
 * `image.copyImage` (no clipboard image API in nsh) and
 * `image.showColorPicker` (no pixel access to a native `Image`).
 */
import { registerActions, type Action } from "../platform/actions";
import { toggleChessboard, toggleGrid, viewerState } from "../ui/imageViewer";

const active = () => viewerState().active;

const actions: Action[] = [
  { id: "image.zoomIn", title: "Zoom In", run: () => active()?.zoom(1) },
  { id: "image.zoomOut", title: "Zoom Out", run: () => active()?.zoom(-1) },
  { id: "image.actualSize", title: "Actual Size", run: () => active()?.actualSize() },
  { id: "image.fitToWindow", title: "Fit Zoom to Window", run: () => active()?.fit() },
  { id: "image.toggleChessboard", title: "Show Chessboard", run: toggleChessboard },
  { id: "image.toggleGrid", title: "Show Grid", run: toggleGrid },
];

export function registerViewerActions(): () => void {
  return registerActions(actions);
}
