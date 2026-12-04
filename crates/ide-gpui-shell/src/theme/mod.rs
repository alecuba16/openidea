mod color;
mod palette;

pub use color::Color;
pub use palette::Palette;

use gpui_kit::px;

/// Islands theme for the GPUI shell. Faithful port of the React frontend's
/// visual system; source of truth: src/styles/tokens.css and DESIGN.md.
#[derive(Clone, Copy, Debug)]
pub struct IslandsTheme {
    pub mode: ThemeMode,
    pub palette: Palette,
    /// Settings › Appearance › Compact mode: `:root[data-compact]` in tokens.css,
    /// `useCompactMode` in the reference's ui/density.ts. Off by default there.
    pub density: Density,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Light,
    Dark,
}

/// ui/density.ts: compact mode is off unless the user turns it on; rows shrink by 2,
/// chrome icons by 4. The tokens it changes live in `Density`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Density {
    #[default]
    Normal,
    /// tokens.css:1590 `:root[data-compact]`.
    Compact,
}

// Typography, from tokens.css --font-* / --fs-* / --lh-* and DESIGN.md.
#[derive(Clone, Copy, Debug)]
pub struct Typography {
    /// --font-ui
    pub font_ui: &'static str,
    /// --font-mono
    pub font_mono: &'static str,
    /// --fs-ui (DESIGN.md body/title 13px)
    pub fs_ui: f32,
    /// --fs-small (DESIGN.md label 12px)
    pub fs_small: f32,
    /// --fs-tiny (DESIGN.md label-tiny 11px)
    pub fs_tiny: f32,
    /// --fs-code (DESIGN.md code 13px)
    pub fs_code: f32,
    /// --fs-input-large (DESIGN.md input-large 15px)
    pub fs_input_large: f32,
    /// --lh-code (DESIGN.md code lineHeight 22px)
    pub lh_code: f32,
    /// DESIGN.md title weight
    pub fw_title: u16,
}

// Radius scale, tokens.css --radius-* / DESIGN.md rounded.
#[derive(Clone, Copy, Debug)]
pub struct Radius {
    /// --radius-small / rounded.small
    pub small: f32,
    /// --radius-control / rounded.control
    pub control: f32,
    /// --radius-row / rounded.row
    pub row: f32,
    /// --radius-selection / rounded.selection
    pub selection: f32,
    /// --radius-tab / rounded.tab
    pub tab: f32,
    /// --radius-toolbar-button / rounded.toolbar-button
    pub toolbar_button: f32,
    /// --radius-tooltip / rounded.tooltip
    pub tooltip: f32,
    /// --radius-popup / rounded.popup
    pub popup: f32,
    /// --island-radius / rounded.island
    pub island: f32,
    /// --radius-popup-large / rounded.popup-large
    pub popup_large: f32,
    /// --radius-dialog / rounded.dialog
    pub dialog: f32,
    /// --radius-combo
    pub combo: f32,
    /// --radius-floating-toolbar
    pub floating_toolbar: f32,
}

// Spacing on the 4px grid, tokens.css --space-*.
#[derive(Clone, Copy, Debug)]
pub struct Spacing {
    /// --space-0-5
    pub half: f32,
    /// --space-1
    pub one: f32,
    /// --space-1-5
    pub one_half: f32,
    /// --space-2
    pub two: f32,
    /// --space-3
    pub three: f32,
    /// --space-4
    pub four: f32,
    /// --island-gap
    pub island_gap: f32,
}

// Sizes that change with Density: tokens.css `:root[data-compact]` (1590-1612)
// overriding the normal values at 338, 353-356, 367 and 438.
#[derive(Clone, Copy, Debug)]
pub struct DensityTokens {
    /// --h-tab: 28px (353) / 24px (1592)
    pub h_tab: f32,
    /// --h-row: 24px (354) / 22px (1593)
    pub h_row: f32,
    /// --h-statusbar: 30px (356) / 24px (1595)
    pub h_statusbar: f32,
    /// --island-radius: 10px (438) / 8px (1601)
    pub island_radius: f32,
    /// --radius-control: 4px (367) / 3px (1608)
    pub radius_control: f32,
    /// --fs-chrome = --fs-ui (338) / --fs-ui - 1px = 12px (1599)
    pub fs_chrome: f32,
}

impl IslandsTheme {
    pub const TYPOGRAPHY: Typography = Typography {
        font_ui: "Inter Variable",
        font_mono: "JetBrains Mono",
        fs_ui: 13.0,
        fs_small: 12.0,
        fs_tiny: 11.0,
        fs_code: 13.0,
        fs_input_large: 15.0,
        lh_code: 22.0,
        fw_title: 600,
    };

    pub const RADIUS: Radius = Radius {
        small: 4.0,
        control: 4.0,
        row: 4.0,
        selection: 5.0,
        tab: 6.0,
        toolbar_button: 6.0,
        tooltip: 6.0,
        popup: 8.0,
        island: 10.0,
        popup_large: 10.0,
        dialog: 10.0,
        combo: 4.0,
        floating_toolbar: 3.0,
    };

    pub const SPACING: Spacing =
        Spacing { half: 2.0, one: 4.0, one_half: 6.0, two: 8.0, three: 12.0, four: 16.0, island_gap: 6.0 };

    pub fn light() -> Self {
        Self { mode: ThemeMode::Light, palette: Palette::LIGHT, density: Density::Normal }
    }

    pub fn dark() -> Self {
        Self { mode: ThemeMode::Dark, palette: Palette::DARK, density: Density::Normal }
    }

    pub fn new(mode: ThemeMode) -> Self {
        Self::with_density(mode, Density::Normal)
    }

    /// The same palette and mode under another density, for the settings switch
    /// that flips `:root[data-compact]`.
    pub fn with_density(mode: ThemeMode, density: Density) -> Self {
        let base = Self::new_densityless(mode);
        Self { density, ..base }
    }

    /// Turns this theme's density on or off, keeping mode and palette; the switch
    /// a later wave calls when the appearance setting changes.
    pub fn set_density(&self, density: Density) -> Self {
        Self { density, ..*self }
    }

    fn new_densityless(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }

    /// The size tokens under the theme's density (tokens.css normal block vs
    /// `:root[data-compact]`).
    pub fn density_tokens(&self) -> DensityTokens {
        match self.density {
            Density::Normal => DensityTokens {
                h_tab: 28.0,
                h_row: 24.0,
                h_statusbar: 30.0,
                island_radius: 10.0,
                radius_control: 4.0,
                fs_chrome: 13.0,
            },
            Density::Compact => DensityTokens {
                h_tab: 24.0,
                h_row: 22.0,
                h_statusbar: 24.0,
                island_radius: 8.0,
                radius_control: 3.0,
                fs_chrome: 12.0,
            },
        }
    }

    // Semantic accessors, matching how the React app composes tokens
    // (DESIGN.md colors + app usage).

    /// The window background around the islands: --bg-frame.
    pub fn frame(&self) -> Color {
        self.palette.bg_frame
    }

    /// Content surfaces sitting on the frame: --bg-island.
    pub fn island(&self) -> Color {
        self.palette.bg_island
    }

    /// Slightly elevated paper (bg-elev, dialogs popups on light): --bg-elev.
    pub fn raised_paper(&self) -> Color {
        self.palette.bg_elev
    }

    /// Popup surface ink for the --shadow-popup single-layer box shadow
    /// (0 6px 20px, alpha varies by theme): --shadow-popup.
    pub fn shadow_popup(&self) -> Color {
        self.palette.shadow_popup
    }

    /// Primary text ink: --fg.
    pub fn ink(&self) -> Color {
        self.palette.fg
    }

    /// --fg-secondary.
    pub fn ink_secondary(&self) -> Color {
        self.palette.fg_secondary
    }

    /// --fg-muted.
    pub fn ink_muted(&self) -> Color {
        self.palette.fg_muted
    }

    /// --fg-faint.
    pub fn ink_faint(&self) -> Color {
        self.palette.fg_faint
    }

    /// 1px separators: --border.
    pub fn hairline(&self) -> Color {
        self.palette.border
    }

    /// Control outlines: --border-strong.
    pub fn control_edge(&self) -> Color {
        self.palette.border_strong
    }

    /// List/tree selected wash: --bg-selected.
    pub fn selection_wash(&self) -> Color {
        self.palette.bg_selected
    }

    /// Workbench blue: --accent (#3871e1 in both modes).
    pub fn accent(&self) -> Color {
        self.palette.accent
    }

    pub fn danger(&self) -> Color {
        self.palette.danger
    }

    pub fn warning(&self) -> Color {
        self.palette.warning
    }

    pub fn success(&self) -> Color {
        self.palette.success
    }

    /// --focus-ring (resolves to --accent).
    pub fn focus_ring(&self) -> Color {
        self.palette.focus_ring
    }

    pub fn link(&self) -> Color {
        self.palette.link
    }

    /// Writes the Islands tokens onto the kit's global Theme so kit-owned
    /// chrome (find bar, hover popover, completion, dialog controls) follows
    /// the app theme. The reference swaps CSS variables on :root; the kit
    /// equivalent is its ThemeColor/ThemeTokens fields. The unmapped kit
    /// fields keep the mode's registered defaults: the caller first loads
    /// the mode through Theme::change, this push lands after, in its own
    /// Theme::update (mode set inside the same edit would have its config
    /// apply overwrite the push, kit theme/mod.rs edit contract).
    pub fn apply_to_kit(&self, kit: &mut gpui_kit::component::theme::Theme) {
        let p = &self.palette;
        kit.mode = match self.mode {
            ThemeMode::Light => gpui_kit::component::theme::ThemeMode::Light,
            ThemeMode::Dark => gpui_kit::component::theme::ThemeMode::Dark,
        };
        // Surface/text pairs: --bg-frame/--fg, --bg-popup/--fg,
        // --bg-editor-inline/--fg (tokens.css surfaces).
        kit.colors.background = p.bg_app.hsla();
        kit.colors.foreground = p.fg.hsla();
        kit.colors.popover = p.bg_popup.hsla();
        kit.colors.popover_foreground = p.fg.hsla();
        kit.colors.title_bar = p.bg_app.hsla();
        kit.colors.title_bar_border = p.border.hsla();
        kit.colors.status_bar = p.bg_app.hsla();
        kit.colors.status_bar_border = p.border.hsla();
        kit.colors.sidebar = p.bg_app.hsla();
        kit.colors.sidebar_border = p.border.hsla();
        kit.colors.sidebar_foreground = p.fg.hsla();
        kit.colors.muted = p.bg_hover.hsla();
        kit.colors.muted_foreground = p.fg_muted.hsla();
        kit.colors.accent = p.accent.hsla();
        kit.colors.accent_foreground = p.fg_on_accent.hsla();
        kit.colors.primary = p.accent.hsla();
        kit.colors.primary_foreground = p.fg_on_accent.hsla();
        kit.colors.secondary = p.bg_control.hsla();
        kit.colors.secondary_foreground = p.fg.hsla();
        kit.colors.border = p.border.hsla();
        // --bg-field / --border-button: controls' resting surface.
        kit.colors.input = p.bg_field.hsla();
        kit.colors.button = p.bg_control.hsla();
        kit.colors.button_foreground = p.fg.hsla();
        kit.colors.button_hover = p.bg_control_hover.hsla();
        kit.colors.ring = p.focus_ring.hsla();
        kit.colors.selection = p.bg_selected.hsla();
        kit.colors.caret = p.caret.hsla();
        kit.colors.link = p.link.hsla();
        kit.colors.link_hover = p.link_hover.hsla();
        // Status families map their base color; kit derives hover/active
        // offsets from them (danger, warning, success, info).
        kit.colors.danger = p.danger.hsla();
        kit.colors.danger_foreground = p.fg_on_accent.hsla();
        kit.colors.warning = p.warning.hsla();
        kit.colors.warning_foreground = p.fg_on_accent.hsla();
        kit.colors.success = p.success.hsla();
        kit.colors.success_foreground = p.fg_on_accent.hsla();
        kit.colors.info = p.info.hsla();
        kit.colors.info_foreground = p.fg_on_accent.hsla();
        // Scrollbar thumbs: --scrollbar-thumb / hover variant.
        kit.colors.scrollbar_thumb = p.scrollbar_thumb.hsla();
        kit.colors.scrollbar_thumb_hover = p.scrollbar_thumb_hover.hsla();
        // --fg-completion-match, the completion menu's matched-text ink
        // (theme.ts:230 reads it; tokens.css:265/:758). The kit's own
        // completion highlight paints cx.theme().blue
        // (completion_menu.rs:138), unmapped until now.
        kit.colors.blue = p.fg_completion_match.hsla();
        kit.radius = px(IslandsTheme::RADIUS.control);
        kit.radius_lg = px(IslandsTheme::RADIUS.dialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_to_kit_maps_dark_mode_and_surfaces() {
        let theme = IslandsTheme::dark();
        let mut kit = gpui_kit::component::theme::Theme::default();
        theme.apply_to_kit(&mut kit);
        assert_eq!(kit.mode, gpui_kit::component::theme::ThemeMode::Dark);
        // --bg-popup #26282c on the kit popover the find bar reads
        // (input/search.rs tokens.popover), --fg for its text.
        assert_eq!(kit.colors.popover, theme.palette.bg_popup.hsla());
        assert_eq!(kit.colors.foreground, theme.palette.fg.hsla());
        assert_eq!(kit.colors.background, theme.palette.bg_app.hsla());
        // checkbox fill stays --bg-checkbox: CommitView.module.css:61-73.
        assert_eq!(kit.colors.input, theme.palette.bg_field.hsla());
        assert_eq!(kit.colors.primary, theme.palette.accent.hsla());
    }

    #[test]
    fn apply_to_kit_maps_light_mode() {
        let theme = IslandsTheme::light();
        let mut kit = gpui_kit::component::theme::Theme::default();
        theme.apply_to_kit(&mut kit);
        assert_eq!(kit.mode, gpui_kit::component::theme::ThemeMode::Light);
        assert_eq!(kit.colors.popover, theme.palette.bg_popup.hsla());
        assert_eq!(kit.colors.border, theme.palette.border.hsla());
        assert_eq!(kit.radius, px(IslandsTheme::RADIUS.control));
    }

    #[test]
    fn apply_to_kit_maps_completion_match_ink_both_modes() {
        // The kit completion menu highlights matched text with
        // cx.theme().blue (completion_menu.rs:138); the reference paints it
        // --fg-completion-match (#2f5eb9 light, #538af9 dark, tokens.css:758/:265).
        for (theme, expect) in [(IslandsTheme::light(), 0x2f5eb9u32), (IslandsTheme::dark(), 0x538af9)] {
            let mut kit = gpui_kit::component::theme::Theme::default();
            theme.apply_to_kit(&mut kit);
            assert_eq!(kit.colors.blue, theme.palette.fg_completion_match.hsla());
            assert_eq!(theme.palette.fg_completion_match, Color::opaque(expect));
        }
    }

    #[test]
    fn light_frame_is_e9eaee() {
        assert_eq!(IslandsTheme::light().frame(), Color::opaque(0xe9eaee));
    }

    #[test]
    fn dark_island_is_191a1c() {
        assert_eq!(IslandsTheme::dark().island(), Color::opaque(0x191a1c));
    }

    #[test]
    fn accent_is_workbench_blue_in_both_modes() {
        let workbench_blue = Color::opaque(0x3871e1);
        assert_eq!(IslandsTheme::light().accent(), workbench_blue);
        assert_eq!(IslandsTheme::dark().accent(), workbench_blue);
    }

    #[test]
    fn every_spacing_value_is_on_the_4px_grid() {
        let s = IslandsTheme::SPACING;
        let all = [s.half, s.one, s.one_half, s.two, s.three, s.four];
        for v in all {
            assert_eq!(v % 2.0, 0.0, "value {v} breaks the 4px grid half-steps");
        }
        for v in [s.one, s.two, s.three, s.four] {
            assert_eq!(v % 4.0, 0.0, "value {v} is not a multiple of 4");
        }
    }

    #[test]
    fn focus_ring_follows_accent() {
        let light = IslandsTheme::light();
        let dark = IslandsTheme::dark();
        assert_eq!(light.focus_ring(), light.accent());
        assert_eq!(dark.focus_ring(), dark.accent());
    }

    #[test]
    fn light_raised_paper_and_ink_match_design_md() {
        let light = IslandsTheme::light();
        assert_eq!(light.raised_paper(), Color::opaque(0xf7f8f9));
        assert_eq!(light.ink(), Color::opaque(0x000000));
        assert_eq!(light.ink_secondary(), Color::opaque(0x5f6269));
        assert_eq!(light.ink_muted(), Color::opaque(0x6c707e));
        assert_eq!(light.ink_faint(), Color::opaque(0x9fa2a8));
        assert_eq!(light.hairline(), Color::opaque(0xe9eaee));
        assert_eq!(light.control_edge(), Color::opaque(0xd1d3d9));
        assert_eq!(light.selection_wash(), Color::opaque(0xd0dffe));
    }

    #[test]
    fn dark_semantics_match_design_md() {
        let dark = IslandsTheme::dark();
        assert_eq!(dark.frame(), Color::opaque(0x26282c));
        assert_eq!(dark.ink(), Color::opaque(0xd1d3d9));
        assert_eq!(dark.ink_muted(), Color::opaque(0x8c8f95));
        assert_eq!(dark.control_edge(), Color::opaque(0x40434a));
        assert_eq!(dark.selection_wash(), Color::opaque(0x2a4371));
    }

    #[test]
    fn typography_matches_design_md() {
        let t = IslandsTheme::TYPOGRAPHY;
        assert_eq!(t.font_ui, "Inter Variable");
        assert_eq!(t.font_mono, "JetBrains Mono");
        assert_eq!(t.fs_ui, 13.0);
        assert_eq!(t.fs_small, 12.0);
        assert_eq!(t.fs_tiny, 11.0);
        assert_eq!(t.fs_input_large, 15.0);
        assert_eq!(t.fs_code, 13.0);
        assert_eq!(t.lh_code, 22.0);
    }

    #[test]
    fn radius_scale_matches_design_md() {
        let r = IslandsTheme::RADIUS;
        assert_eq!(r.small, 4.0);
        assert_eq!(r.control, 4.0);
        assert_eq!(r.row, 4.0);
        assert_eq!(r.selection, 5.0);
        assert_eq!(r.tab, 6.0);
        assert_eq!(r.popup, 8.0);
        assert_eq!(r.island, 10.0);
        assert_eq!(r.dialog, 10.0);
    }

    #[test]
    fn hsla_round_trips_accent() {
        // Rgba -> Hsla is a float conversion; channel data survives within f32
        // precision.
        let hsla = IslandsTheme::light().accent().hsla();
        let rgba: gpui_kit::Rgba = hsla.into();
        let expected = gpui_kit::rgba(0x3871e1ff);
        for (got, want) in [(rgba.r, expected.r), (rgba.g, expected.g), (rgba.b, expected.b), (rgba.a, expected.a)] {
            assert!((got - want).abs() < 0.01, "channel drifted: {got} vs {want}");
        }
    }

    #[test]
    fn density_defaults_to_normal_like_the_reference() {
        // ui/density.ts: `create<boolean>(() => false)` — compact is off until
        // the user turns it on.
        assert_eq!(IslandsTheme::light().density, Density::Normal);
        assert_eq!(IslandsTheme::dark().density, Density::Normal);
        assert_eq!(IslandsTheme::new(ThemeMode::Light).density, Density::Normal);
    }

    #[test]
    fn normal_density_tokens_match_tokens_css() {
        // tokens.css: --h-tab 28 (353), --h-row 24 (354), --h-statusbar 30 (356),
        // --island-radius 10 (438), --radius-control 4 (367), --fs-chrome = --fs-ui 13 (338).
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let t = IslandsTheme::new(mode).density_tokens();
            assert_eq!(t.h_tab, 28.0);
            assert_eq!(t.h_row, 24.0);
            assert_eq!(t.h_statusbar, 30.0);
            assert_eq!(t.island_radius, 10.0);
            assert_eq!(t.radius_control, 4.0);
            assert_eq!(t.fs_chrome, 13.0);
        }
    }

    #[test]
    fn compact_density_tokens_match_tokens_css() {
        // tokens.css `:root[data-compact]`: --h-tab 24 (1592), --h-row 22 (1593),
        // --h-statusbar 24 (1595), --island-radius 8 (1601), --radius-control 3 (1608),
        // --fs-chrome = --fs-ui - 1px = 12 (1599).
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let t = IslandsTheme::with_density(mode, Density::Compact).density_tokens();
            assert_eq!(t.h_tab, 24.0);
            assert_eq!(t.h_row, 22.0);
            assert_eq!(t.h_statusbar, 24.0);
            assert_eq!(t.island_radius, 8.0);
            assert_eq!(t.radius_control, 3.0);
            assert_eq!(t.fs_chrome, 12.0);
        }
    }

    #[test]
    fn switching_density_keeps_mode_and_palette() {
        for (mode, palette) in [(ThemeMode::Light, Palette::LIGHT), (ThemeMode::Dark, Palette::DARK)] {
            let compact = IslandsTheme::with_density(mode, Density::Compact);
            assert_eq!(compact.density, Density::Compact);
            assert_eq!(compact.mode, mode);
            let flipped = compact.set_density(Density::Normal);
            assert_eq!((flipped.density, flipped.mode), (Density::Normal, mode));
            assert!(flipped.palette.bg_frame == palette.bg_frame && flipped.palette.accent == palette.accent);
            assert_eq!(flipped.density_tokens().h_row, 24.0);
        }
    }
}
