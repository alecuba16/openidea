/**
 * The title bar's project identity, from the reference's
 * `src/workbench/projectColor.ts`: IDEA's initials and one of nine colour
 * slots derived from the name. Pure, so the widget and its tests share it.
 */

export const PROJECT_COLOR_COUNT = 9;

/** First letter plus the next capital of the leading word: "MyProject" → "MP", "idea" → "I". */
function camelInitials(text: string): string {
  const word = /\p{L}[\p{L}\p{N}]*/u.exec(text)?.[0] ?? "";
  const [first, ...rest] = [...word];
  if (!first) return "";
  const capital = rest.find((c) => c !== c.toLowerCase());
  return (first + (capital ?? "")).toUpperCase();
}

/**
 * IDEA's `AvatarUtils.initials`: two camel-case capitals, else the first letters
 * of the first and last words, else one letter.
 */
export function projectInitials(name: string): string {
  const text = name.trim();
  const camel = camelInitials(text);
  if (camel.length === 2) return camel;
  for (const separators of [" ", ",", "-", "_", ".", "`'\""]) {
    const words = text.split(new RegExp(`[${separators}]`)).filter(Boolean);
    if (words.length >= 2) return ([...words[0]!][0]! + [...words.at(-1)!][0]!).toUpperCase();
  }
  return camel || "?";
}

/** Stable 1-based colour slot for a project name, the reference's own hash. */
export function projectColorIndex(name: string): number {
  let h = 0;
  for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) | 0;
  return (Math.abs(h) % PROJECT_COLOR_COUNT) + 1;
}
