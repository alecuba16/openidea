//! Islands themes ported from `src/styles/tokens.css`. That file stays the
//! source of truth; every value here must trace back to a token.

use gpui_kit::prelude::*;

#[derive(Clone, Copy)]
pub struct Palette {
    /// `--bg-app`: the grey frame behind the content islands.
    pub bg_app: Hsla,
    /// `--bg-elev`: an island's surface.
    pub bg_elev: Hsla,
    /// `--bg-popup`: popovers, menus, palettes.
    pub bg_popup: Hsla,
    /// `--fg`: body text on an island.
    pub fg: Hsla,
    /// `--fg-subtle`: secondary text.
    pub fg_subtle: Hsla,
    /// `--accent`: the single cool accent.
    pub accent: Hsla,
}

impl Palette {
    /// Islands Dark: the `:root` values in `tokens.css`.
    pub fn dark() -> Self {
        Self {
            bg_app: rgb(0x191a1c),
            bg_elev: rgb(0x202124),
            bg_popup: rgb(0x282a2e),
            fg: rgb(0xe6e7e8),
            fg_subtle: rgb(0x9aa0a6),
            accent: rgb(0x6ea8dc),
        }
    }

    /// Islands Light: `:root[data-theme="light"]`, the default.
    pub fn light() -> Self {
        Self {
            bg_app: rgb(0xf1f1f2),
            bg_elev: rgb(0xffffff),
            bg_popup: rgb(0xffffff),
            fg: rgb(0x1f1f20),
            fg_subtle: rgb(0x6c6f73),
            accent: rgb(0x2f6fb3),
        }
    }
}

/// The theme global views read colors from, mirroring zed's ActiveTheme.
#[derive(Clone)]
pub struct Theme {
    pub palette: Palette,
}

impl Global for Theme {}

pub fn init(cx: &mut App, palette: Palette) {
    cx.set_global(Theme { palette });
}

pub fn theme(cx: &App) -> &Theme {
    cx.global::<Theme>()
}

fn rgb(hex: u32) -> Hsla {
    rgba(((hex as u64) << 8 | 0xff) as u32)
}