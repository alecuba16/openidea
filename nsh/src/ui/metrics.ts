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
  /** `--titlebar-tool-button`: the title bar's own buttons, the gear among them. */
  titlebarButton: 30,
  /** `--h-navigationbar`: the Navigation Bar row when View > Appearance puts it above the editor. */
  navigationBar: 26,
  /** `--h-toolbar-widget` and `--w-titlebar-dropdown`: the project / VCS / run dropdowns. */
  toolbarWidget: 30,
  /** The project widget's avatar, an IDEA colour slot with the name's initials. */
  projectAvatar: 20,
  /** `.chevron` in the reference's TitleBar: `--toolbar-dropdown-chevron-gap` 2 + 16px glyph. */
  toolbarChevron: 24,
  row: 22,
  /** `--h-list-row`: menu and popup rows, the reference's `MenuList` item height. */
  listRow: 24,
  radius: 8,
  radiusControl: 4,
  /** The reference's `--island-gap`. */
  islandGap: 6,
  /** `--island-edge`: IDEA paints each island inside its bounds (borderWidth / 2). */
  islandEdge: 3,
} as const;

export const font = {
  body: 13,
  small: 12,
  title: 13,
  mono: 13,
} as const;
