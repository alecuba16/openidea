use gpui_kit::Hsla;

// A color as stored in tokens.css: 0xRRGGBBAA.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Color {
    pub rgba: u32,
}

impl Color {
    // Opaque #RRGGBB shorthand value.
    pub const fn opaque(hex: u32) -> Self {
        Self { rgba: (hex << 8) | 0xFF }
    }

    // 8-digit #RRGGBBAA value (translucent hover washes, scrims).
    pub const fn rgba8(rgba: u32) -> Self {
        Self { rgba }
    }

    pub const TRANSPARENT: Color = Color { rgba: 0 };

    pub fn hsla(&self) -> Hsla {
        gpui_kit::rgba(self.rgba).into()
    }
}
