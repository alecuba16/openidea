/**
 * Where a modal dialog's card sits in the window.
 *
 * The reference's modal layer is a flex backdrop with `align-items: center` and
 * `justify-content: center` (`src/ui/Dialog.module.css` `.backdrop`), so a dialog
 * is centred: at 1440x900 its 980x720 Settings window is at x230 y90, exactly
 * `(1440 - 980) / 2` and `(900 - 720) / 2` (ref3/ref-gear-dialogs.json). The one
 * exception is `position="top"`, which its `.top` class anchors at `padding-top:
 * 10vh` (the Keymap Reference, the Search Everywhere overlay and the pickers).
 *
 * nsh's `Dialog` has no placement prop (nsh/.nsh/types/nsh/base.d.ts DialogProps):
 * its popup view draws at the window's origin, so the card is offset from the
 * view's top-left corner by a margin instead. This module is that margin, so
 * every centred dialog computes it the same way.
 */
import { windowSize } from "nsh";

/** The margin a card of `width` x `height` needs to sit centred in the window. */
export function centreMargin(width: number, height: number): { marginLeft: number; marginTop: number } {
  const size = windowSize();
  return {
    marginLeft: Math.max(0, (size.width - width) / 2),
    marginTop: Math.max(0, (size.height - height) / 2),
  };
}

/**
 * Horizontally centred, with the card's own height: a dialog whose card grows
 * with its content (the data source dialog) has no height to subtract, so only
 * the left margin is set and the reference's flex backdrop's vertical centring
 * is left to the card's own flow (a dialog that needs it measures its card and
 * uses `centreMargin`, as the svn dialogs do).
 */
export function centreLeft(width: number): { marginLeft: number } {
  const size = windowSize();
  return { marginLeft: Math.max(0, (size.width - width) / 2) };
}

/**
 * The reference's `.top` anchor: `align-items: flex-start; padding-top: 10vh`
 * (`src/ui/Dialog.module.css` `.top`), horizontally centred.
 */
export function topMargin(width: number): { marginLeft: number; marginTop: number } {
  const size = windowSize();
  return {
    marginLeft: Math.max(0, (size.width - width) / 2),
    marginTop: Math.max(0, (size.height * 10) / 100),
  };
}
