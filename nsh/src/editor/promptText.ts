/**
 * The alert with a text field.
 *
 * nsh restores the focus to the editor when its alert closes, and the Enter
 * that confirmed the alert then reaches the buffer as a newline at the old
 * caret, shifting every offset below it. Blurring the editor before the alert
 * keeps that Enter out, and the focus goes back afterwards when the editor had
 * it, so typing resumes where it was without stealing focus from a panel.
 */
import { AlertDialog, type AlertDialogOptions, type AlertDialogResult } from "nsh/base";
import { editorHasFocus, editorRef } from "./EditorArea";

export async function promptText(options: AlertDialogOptions): Promise<AlertDialogResult> {
  const editor = editorRef();
  const hadFocus = editorHasFocus();
  if (hadFocus) editor?.blur();
  try {
    return await AlertDialog.show(options);
  } finally {
    if (hadFocus) editor?.focus();
  }
}
