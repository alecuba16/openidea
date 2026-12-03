mod color;
mod palette;

pub use color::Color;
pub use palette::Palette;

/// Islands theme for the GPUI shell. Faithful port of the React frontend's
/// visual system; source of truth: src/styles/tokens.css and DESIGN.md.
#[derive(Clone, Copy, Debug)]
pub struct IslandsTheme {
    pub mode: ThemeMode,
    pub palette: Palette,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Light,
    Dark,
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
        Self { mode: ThemeMode::Light, palette: Palette::LIGHT }
    }

    pub fn dark() -> Self {
        Self { mode: ThemeMode::Dark, palette: Palette::DARK }
    }

    pub fn new(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
