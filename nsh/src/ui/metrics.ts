/**
 * Islands' layout metrics, from `src/styles/tokens.css` and `DESIGN.md`.
 *
 * Kept as numbers here because nsh lays out in points and reads no CSS: the
 * values are the same ones the desktop app uses, so the two shells line up
 * when compared side by side.
 */
export const metrics = {
  titlebar: 40,
  statusbar: 32,
  stripe: 40,
  stripeButton: 30,
  /** `--h-titlebar - --stripe-icon-button`: buttons repeat at the title bar's pitch. */
  stripeGap: 10,
  /** `--stripe-outer-padding` / `--stripe-inner-padding`. */
  stripePad: 5,
  stripeIcon: 20,
  tabStrip: 38,
  toolwindowHeader: 41,
  row: 22,
  radius: 8,
  radiusControl: 4,
  islandGap: 4,
} as const;

export const font = {
  body: 13,
  small: 12,
  title: 13,
  mono: 13,
} as const;
