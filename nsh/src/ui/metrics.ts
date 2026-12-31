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
  tabStrip: 40,
  /** `--h-tab` (tokens.css:430): the tab itself, 28 tall inside the 40 strip. */
  tab: 28,
  /** `Tabs variant="compact"` in a tool window header: the strip `--h-tab` 28
   *  (Tabs.module.css:27), each tab `calc(100% - 6px)` 22 with min-height 22
   *  (Tabs.module.css:46-48, measured live on the TODO header: 28/22). */
  headerTabStrip: 28,
  headerTab: 22,
  /** `--radius-tab` (tokens.css): the reference's tab corner, 6px. */
  radiusTab: 6,
  /** `--h-field` (tokens.css:441): the find bar's rows, 28 tall. */
  field: 28,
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
  /** `--h-list-row` (tokens.css:432): the reference's regular tree/list row, 24 tall.
   *  The compact 22 lives under `:root[data-compact]` (tokens.css:1819), which the
   *  reference's `appearance.compactMode` setting opts into (default off,
   *  behaviorSchema.ts:278); the port has no compact setting, so it draws the default. */
  row: 24,
  /** `--h-control` (tokens.css:521): the reference's small `Button` height. */
  control: 24,
  /** `--h-list-row`: menu and popup rows, the reference's `MenuList` item height. */
  listRow: 24,
  radius: 8,
  radiusControl: 4,
  /** `--radius-popup-large` (tokens.css:445): the reference's `Popup` surface, so the context menu's own popup. */
  radiusPopup: 10,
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
