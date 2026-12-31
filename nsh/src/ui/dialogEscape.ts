/**
 * The dialogs' Escape key. The Dialog primitive closes on Escape natively, but
 * the default keymap also binds `escape` to `toolwindow.focusEditor`
 * (keymap.ts:466) and nsh's keymap has no contexts, so the newest binding wins:
 * once the shell binds the default keymap, a dialog's own Escape never fires.
 * Each dialog therefore binds the key itself, in the shape findBar already uses
 * (`when: "always"` takes it inside a focused input too, `overFocused: true`
 * takes it over a focused input's own handling), and only while it is open.
 *
 * The binding rebinds on the cleanup of a module-scope `effect`, so the newest
 * open dialog holds the key and the first Escape closes the top one. No
 * central dialog observation exists in the platform (a dialog can only be
 * watched through its own `onOpenChange`), which is why the guard signal is
 * the dialog's own `open` signal here.
 */
import { effect, keymap } from "nsh";

/**
 * Binds Escape to `close` while `isOpen()` reads true, at module scope next to
 * the dialog's `open` signal. Never mutates `isOpen` itself: the dialog's own
 * close path (busy guards included) is what the handler must call, so the
 * guards stay in one place.
 */
export function bindDialogEscape(isOpen: () => boolean, close: () => void): void {
  effect(() => {
    if (!isOpen()) return;
    const unbind = keymap.bind(
      "escape",
      () => {
        close();
      },
      { overFocused: true, when: "always" },
    );
    return () => unbind();
  });
}
