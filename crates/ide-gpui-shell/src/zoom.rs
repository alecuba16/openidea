//! IDE zoom (View › Appearance › Zoom IDE, appearanceRuntime.ts:140-192):
//! the ZOOM_STEPS table and `nextZoom`, verbatim from the reference, plus
//! the theme side that applies a zoom percent to the font sizes. The
//! persisted `appearance.zoom` (50-300, settings row) is the source of
//! truth; the shell loads it with the theme and re-reads it on settings
//! commits (settings/mod.rs's event flows).

/// ZOOM_STEPS verbatim (appearanceRuntime.ts:140). Same table = same UX;
/// database/diagram.rs's clamp/step zoom is a different table, do not mix.
pub const ZOOM_STEPS: [u32; 13] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

/// ZOOM_LIMITS (appearanceRuntime.ts:137-138).
pub const ZOOM_MIN: u32 = 50;
pub const ZOOM_MAX: u32 = 300;

/// nextZoom verbatim (appearanceRuntime.ts:143-147): the first step past
/// `current` in `direction`, clamped to the limits; no step past the end
/// stays at `current`.
pub fn next_zoom(current: u32, direction: i32) -> u32 {
    let steps: Vec<u32> = if direction > 0 { ZOOM_STEPS.to_vec() } else { ZOOM_STEPS.iter().rev().copied().collect() };
    let hit = steps.iter().copied().find(|&z| if direction > 0 { z > current } else { z < current }).unwrap_or(current);
    hit.clamp(ZOOM_MIN, ZOOM_MAX)
}

/// A zoom percent out of the settings range; 100 when unset. The row binds
/// 50-300 (settings/model.rs), invalid values fall back to 100 like the
/// reference's validateSettings.
pub fn normalize_zoom(zoom: u32) -> u32 {
    zoom.clamp(ZOOM_MIN, ZOOM_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_in_walks_the_table_upwards() {
        assert_eq!(next_zoom(100, 1), 110);
        assert_eq!(next_zoom(110, 1), 125);
        assert_eq!(next_zoom(125, 1), 150);
        assert_eq!(next_zoom(90, 1), 100);
        assert_eq!(next_zoom(50, 1), 67);
    }

    #[test]
    fn zoom_out_walks_the_table_downwards() {
        assert_eq!(next_zoom(100, -1), 90);
        assert_eq!(next_zoom(110, -1), 100);
        assert_eq!(next_zoom(150, -1), 125);
        assert_eq!(next_zoom(67, -1), 50);
    }

    #[test]
    fn the_ends_stay_put() {
        assert_eq!(next_zoom(300, 1), 300);
        assert_eq!(next_zoom(250, 1), 300);
        assert_eq!(next_zoom(50, -1), 50);
        assert_eq!(next_zoom(51, -1), 50);
    }

    #[test]
    fn a_value_between_steps_jumps_to_the_next_one() {
        // The table is the ladder, not the current value: an off-table
        // percent still lands on a step (nextZoom's find, not its arithmetic).
        assert_eq!(next_zoom(105, 1), 110);
        assert_eq!(next_zoom(105, -1), 100);
        assert_eq!(next_zoom(70, 1), 75);
    }

    #[test]
    fn normalize_clamps_into_the_range() {
        assert_eq!(normalize_zoom(100), 100);
        assert_eq!(normalize_zoom(10), 50);
        assert_eq!(normalize_zoom(999), 300);
    }

    #[test]
    fn with_zoom_scales_the_theme_font_sizes() {
        let base = ide_gpui::platform::theme::Theme::TYPOGRAPHY;
        let theme = ide_gpui::platform::theme::Theme::light();
        let plain = theme.typography();
        assert_eq!(plain.fs_ui, base.fs_ui, "the base theme is the const");
        let zoomed = theme.with_zoom(200).typography();
        assert_eq!(zoomed.fs_ui, base.fs_ui * 2.0);
        assert_eq!(zoomed.fs_small, base.fs_small * 2.0);
        assert_eq!(zoomed.fs_tiny, base.fs_tiny * 2.0);
        assert_eq!(zoomed.fs_code, base.fs_code * 2.0);
        assert_eq!(zoomed.lh_code, base.lh_code * 2.0);
        assert_eq!(zoomed.font_ui, plain.font_ui, "families stay");
    }
}
