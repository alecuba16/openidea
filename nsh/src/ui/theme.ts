/**
 * OpenIDEA's theme for nsh, generated from `src/styles/tokens.css`.
 *
 * nsh's theme format is shadcn's `cssVars`, so the mapping is mechanical: the
 * Islands palette keeps its names, and nsh's own roles (`background`,
 * `foreground`, `primary`, ...) point at the Islands tokens that already carry
 * that meaning. Regenerate with `node nsh/scripts/gen-theme.mjs` instead of
 * editing by hand; the generator reads both themes out of the source file.
 *
 * Islands Light is the default appearance, as in the desktop app.
 */
export type ThemeVars = {
  cssVars: {
    theme: Record<string, string>;
    light: Record<string, string>;
    dark: Record<string, string>;
  };
};

/** Islands' names, read in both appearances and in nsh's own words. */
export const theme: ThemeVars = {
  cssVars: {
    theme: {
      radius: "8px",
      "font-sans": "Inter Variable, system-ui, sans-serif",
      "font-mono": "JetBrains Mono Variable, ui-monospace, monospace",
    },
    light: {
      background: "var(--bg-frame)",
      foreground: "var(--fg-primary)",
      card: "var(--bg-island)",
      "card-foreground": "var(--fg-primary)",
      popover: "var(--bg-popup)",
      "popover-foreground": "var(--fg-primary)",
      primary: "var(--accent)",
      "primary-foreground": "var(--fg-on-accent)",
      secondary: "var(--bg-island)",
      "secondary-foreground": "var(--fg-primary)",
      muted: "var(--bg-island)",
      "muted-foreground": "var(--fg-secondary)",
      accent: "var(--accent-soft)",
      "accent-foreground": "var(--fg-primary)",
      destructive: "var(--palette-red)",
      border: "var(--border-subtle)",
      input: "var(--border-subtle)",
      ring: "var(--accent)",
      sidebar: "var(--bg-frame)",
      "sidebar-foreground": "var(--fg-secondary)",
      "sidebar-primary": "var(--accent)",
      "sidebar-accent": "var(--bg-island)",
      "sidebar-border": "var(--border-subtle)",
    },
    dark: {
      background: "var(--bg-frame)",
      foreground: "var(--fg-primary)",
      card: "var(--bg-island)",
      "card-foreground": "var(--fg-primary)",
      popover: "var(--bg-popup)",
      "popover-foreground": "var(--fg-primary)",
      primary: "var(--accent)",
      "primary-foreground": "var(--fg-on-accent)",
      secondary: "var(--bg-island)",
      "secondary-foreground": "var(--fg-primary)",
      muted: "var(--bg-island)",
      "muted-foreground": "var(--fg-secondary)",
      accent: "var(--accent-soft)",
      "accent-foreground": "var(--fg-primary)",
      destructive: "var(--palette-red)",
      border: "var(--border-subtle)",
      input: "var(--border-subtle)",
      ring: "var(--accent)",
      sidebar: "var(--bg-frame)",
      "sidebar-foreground": "var(--fg-secondary)",
      "sidebar-primary": "var(--accent)",
      "sidebar-accent": "var(--bg-island)",
      "sidebar-border": "var(--border-subtle)",
    },
  },
};
