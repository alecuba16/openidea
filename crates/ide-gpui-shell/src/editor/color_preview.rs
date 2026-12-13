//! colorPreview.gutter (features/color-preview): a swatch in the gutter's
//! icon column for each color literal of a line, painted in the literal's
//! own color. The TS resolves `var()` usages against the project's CSS and
//! opens a picker on click; the port has no CSS custom-property index,
//! so only the literals paint (colors.ts findColors'
//! hex / rgb() / rgba() / hsl() / hsla() forms, MAX_SWATCHES per line) and
//! a var() swatch stays unported (colors.ts varColors needs the sheet
//! index; gutter.rs's diagnostic-marks pattern).
//! A plain left click on a swatch row opens the color picker
//! (gutter.ts pickColor) and Apply writes the new color back through the
//! buffer in the literal's own format (colors.ts formatColor).

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use gpui_kit::gpui::Hsla;

/// gutter.ts MAX_LINE: longer lines are not scanned.
const MAX_LINE: usize = 2000;
/// gutter.ts MAX_SWATCHES: swatches per line.
const MAX_SWATCHES: usize = 4;
/// The swatch glyph, gpui-kit-assets' droplet (ColorPreview.module.css's
/// round swatch stand-in).
const SWATCH_ICON: &str = "icons/droplet.svg";

/// One swatch: the literal's byte span and its color.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorSwatch {
    pub from: usize,
    pub to: usize,
    pub color: Hsla,
    /// The literal as written (findColors' `text`), kept for the
    /// format-preserving write-back (formatColor's `original`).
    pub text: String,
    /// bf1b4ce8d: a hex literal in a language that writes alpha first
    /// (colors.ts `argb`, AXAML's `#AARRGGBB`/`#ARGB`), including when
    /// adding alpha to an opaque color.
    pub argb: bool,
}

/// The row-mapped mark the provider paints: the 0-based buffer line the
/// literal falls on (one mark per row; a line's later literals collapse
/// into it, the gutter paints one icon per row).
#[derive(Clone, Debug, PartialEq)]
pub struct ColorRowMark {
    pub row: usize,
    pub color: Hsla,
}

/// colors.ts findColors: the color literals of `text`, scan order, at most
/// MAX_SWATCHES per line and none on lines past MAX_LINE. `alpha_first` is
/// the document language's hex order (colors.ts ALPHA_FIRST, AXAML alone):
/// its hex literals are `#AARRGGBB`/`#ARGB`, tagged `argb` whatever their
/// length (bf1b4ce8d). Pure, unit-tested below.
pub fn swatches(text: &str, alpha_first: bool) -> Vec<ColorSwatch> {
    let mut out = Vec::new();
    let mut line_start = 0usize;
    for line in text.split_inclusive('\n') {
        if line.len() <= MAX_LINE {
            let mut found = 0;
            let mut idx = 0usize;
            while found < MAX_SWATCHES {
                let Some((at, len, color)) = literal_at(&line[idx..], alpha_first) else { break };
                let from = line_start + idx + at;
                let text = line[idx + at..idx + at + len].to_string();
                let argb = alpha_first && text.starts_with('#');
                out.push(ColorSwatch { from, to: from + len, color, text, argb });
                found += 1;
                idx += at + len;
            }
        }
        line_start += line.len();
    }
    out
}

/// The swatches as row marks: one per line that has any, its first
/// literal's color (the row the gutter icon column is keyed on).
pub fn row_marks(text: &str, swatches: &[ColorSwatch]) -> Vec<ColorRowMark> {
    let mut rows: Vec<ColorRowMark> = Vec::new();
    for swatch in swatches {
        let row = text[..swatch.from.min(text.len())].bytes().filter(|b| *b == b'\n').count();
        if rows.last().is_none_or(|mark| mark.row != row) {
            rows.push(ColorRowMark { row, color: swatch.color });
        }
    }
    rows
}

/// The first color literal in `s`: hex, rgb()/rgba(), hsl()/hsla().
fn literal_at(s: &str, alpha_first: bool) -> Option<(usize, usize, Hsla)> {
    if let Some((i, _)) = s.char_indices().find(|(_, c)| *c == '#')
        && let Some((len, color)) = hex_at(&s[i..], alpha_first)
    {
        return Some((i, len, color));
    }
    ["rgb(", "rgba(", "hsl(", "hsla("]
        .iter()
        .find_map(|f| s.find(f).and_then(|at| func_at(s, at).map(|(len, color)| (at, len, color))))
}

/// A `#rgb` / `#rrggbb` / `#rrggbbaa` literal at the start of `s`, or
/// with `alpha_first` AXAML's `#argb` / `#aarrggbb` (the alpha digit(s)
/// first, colors.ts cssColor's rotation).
fn hex_at(s: &str, alpha_first: bool) -> Option<(usize, Hsla)> {
    let digits: String = s[1..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    let channel = |from: usize, to: usize| u8::from_str_radix(&digits[from..to], 16).ok();
    let expanded = |i: usize| channel(i, i + 1).map(|v| v * 17);
    match (digits.len(), alpha_first) {
        // A three-digit literal reads as CSS #rgb even in AXAML: colors.ts
        // cssColor rotates only the alpha-first lengths (5/9).
        (3, _) => {
            let r = expanded(0)?;
            let g = expanded(1)?;
            let b = expanded(2)?;
            Some((4, rgba(r as f32, g as f32, b as f32, 1.0)))
        }
        (4, true) => {
            // #ARGB: alpha, then the channels.
            let a = expanded(0)?;
            let r = expanded(1)?;
            let g = expanded(2)?;
            let b = expanded(3)?;
            Some((5, rgba(r as f32, g as f32, b as f32, a as f32 / 255.0)))
        }
        (6, _) => {
            let r = channel(0, 2)?;
            let g = channel(2, 4)?;
            let b = channel(4, 6)?;
            Some((7, rgba(r as f32, g as f32, b as f32, 1.0)))
        }
        (8, false) => {
            let r = channel(0, 2)?;
            let g = channel(2, 4)?;
            let b = channel(4, 6)?;
            let a = channel(6, 8)?;
            Some((9, rgba(r as f32, g as f32, b as f32, a as f32 / 255.0)))
        }
        (8, true) => {
            // #AARRGGBB (bf1b4ce8d): alpha first, as AXAML writes it.
            let a = channel(0, 2)?;
            let r = channel(2, 4)?;
            let g = channel(4, 6)?;
            let b = channel(6, 8)?;
            Some((9, rgba(r as f32, g as f32, b as f32, a as f32 / 255.0)))
        }
        _ => None,
    }
}

/// An `rgb(a)` / `hsl(a)` functional literal starting at `at`.
fn func_at(s: &str, at: usize) -> Option<(usize, Hsla)> {
    let open = s[at..].find('(')? + at;
    let close = s[open..].find(')')? + open;
    let inner = &s[open + 1..close];
    let nums: Vec<f32> = inner.split(',').map(str::trim).filter_map(parse_num).collect();
    let name = &s[at..open];
    let len = close - at + 1;
    match name {
        "rgb" | "rgba" if nums.len() >= 3 => {
            let (r, g, b) = (clamp255(nums[0]), clamp255(nums[1]), clamp255(nums[2]));
            let a = nums.get(3).copied().unwrap_or(1.0).clamp(0.0, 1.0);
            Some((len, rgba(r, g, b, a)))
        }
        "hsl" | "hsla" if nums.len() >= 3 => {
            let (h, sat, lig) = (nums[0], nums[1] / 100.0, nums[2] / 100.0);
            let a = nums.get(3).copied().unwrap_or(1.0).clamp(0.0, 1.0);
            Some((len, hsla(h, sat, lig, a)))
        }
        _ => None,
    }
}

/// `12`, `12.5`, `50%`, `0.5` - colors.ts's number forms.
fn parse_num(part: &str) -> Option<f32> {
    part.strip_suffix('%').unwrap_or(part).parse::<f32>().ok()
}

fn clamp255(v: f32) -> f32 {
    v.clamp(0.0, 255.0)
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Hsla {
    Hsla { h: hue_of(r, g, b), s: saturation_of(r, g, b), l: lightness_of(r, g, b), a }
}

fn hsla(h: f32, s: f32, l: f32, a: f32) -> Hsla {
    let h = ((h % 360.0) + 360.0) % 360.0;
    Hsla { h: h / 360.0, s, l, a }
}

fn hue_of(r: f32, g: f32, b: f32) -> f32 {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if (max - min).abs() < f32::EPSILON {
        return 0.0;
    }
    let d = max - min;
    let h = if max == r {
        60.0 * ((g - b) / d)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    ((h % 360.0) + 360.0) % 360.0 / 360.0
}

fn lightness_of(r: f32, g: f32, b: f32) -> f32 {
    (r.max(g).max(b) + r.min(g).min(b)) / 510.0
}

fn saturation_of(r: f32, g: f32, b: f32) -> f32 {
    let l = lightness_of(r, g, b);
    let d = (r.max(g).max(b) - r.min(g).min(b)) / 255.0;
    if l <= 0.0 || l >= 1.0 { 0.0 } else { (d / (1.0 - (2.0 * l - 1.0).abs())).clamp(0.0, 1.0) }
}

/// The picker's working value (ui/colorPickerValues.ts Rgba): 0-255
/// channels and 0-1 alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RgbaValue {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// colorPickerValues.ts hex2: one channel as two lowercase hex digits.
fn hex2(v: f32) -> String {
    format!("{:02x}", v.clamp(0.0, 255.0).round() as u8)
}

/// colorPickerValues.ts toHex6: `#rrggbb`.
pub fn to_hex6(v: RgbaValue) -> String {
    format!("#{}{}{}", hex2(v.r), hex2(v.g), hex2(v.b))
}

/// colorPickerValues.ts toHex8: `#rrggbbaa`.
pub fn to_hex8(v: RgbaValue) -> String {
    format!("{}{}", to_hex6(v), hex2(v.a * 255.0))
}

/// colorPickerValues.ts fromHex: `#rgb`, `#rrggbb`, `#rrggbbaa` (case
/// insensitive, leading `#` optional), six-digit is opaque.
pub fn from_hex(hex: &str) -> Option<RgbaValue> {
    let digits: String = hex.strip_prefix('#').unwrap_or(hex).chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let channel = |from: usize, to: usize| u8::from_str_radix(&digits[from..to], 16).ok();
    match digits.len() {
        3 => {
            let d = |i: usize| u8::from_str_radix(&digits[i..i + 1], 16).ok() as Option<u8>;
            let expand = |i: usize| d(i).map(|v| v * 17);
            Some(RgbaValue { r: expand(0)? as f32, g: expand(1)? as f32, b: expand(2)? as f32, a: 1.0 })
        }
        6 => Some(RgbaValue { r: channel(0, 2)? as f32, g: channel(2, 4)? as f32, b: channel(4, 6)? as f32, a: 1.0 }),
        8 => Some(RgbaValue {
            r: channel(0, 2)? as f32,
            g: channel(2, 4)? as f32,
            b: channel(4, 6)? as f32,
            a: channel(6, 8)? as f32 / 255.0,
        }),
        _ => None,
    }
}

/// colors.ts toHsl: hue 0-360, saturation and lightness 0-100.
fn to_hsl(v: RgbaValue) -> (f32, f32, f32) {
    let (r, g, b) = (v.r / 255.0, v.g / 255.0, v.b / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d.abs() < f32::EPSILON {
        return (0.0, 0.0, l * 100.0);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s * 100.0, l * 100.0)
}

fn round(v: f32, digits: u32) -> String {
    let factor = 10f32.powi(digits as i32);
    format!("{}", ((v * factor).round() / factor))
}

/// colors.ts formatColor: `rgba` written back in the original literal's
/// format - hex keeps its case and whether it had alpha (a short literal
/// stays short when the new color allows it), a function keeps its name
/// and separators, hsl gets hue and two percentage components. The port's
/// swatches only cover hex, rgb()/rgba() and hsl()/hsla() (findColors'
/// scanned forms), so those are the originals this handles; TS's int,
/// name and modern-function originals have no swatch on the port side.
pub fn format_color(rgba: RgbaValue, original: &str, argb: bool) -> String {
    let upper = original.chars().any(|c| c.is_ascii_uppercase());
    let alpha = rgba.a;
    let has_alpha = alpha < 1.0;
    if original.starts_with('#') {
        let short = original.len() == 4 || original.len() == 5;
        let had_alpha = original.len() == 5 || original.len() == 9;
        let a = if had_alpha || has_alpha { hex2(alpha * 255.0) } else { String::new() };
        // bf1b4ce8d: AXAML writes alpha first (#AARRGGBB), so the alpha
        // rides ahead of the channels, not after them.
        let mut hex = if argb { format!("#{}{}", a, &to_hex6(rgba)[1..]) } else { format!("{}{}", to_hex6(rgba), a) };
        if short && hex.len() >= 5 {
            let digits: Vec<char> = hex[1..].chars().collect();
            let pairs: Vec<&[char]> = digits.chunks(2).collect();
            if pairs.iter().all(|p| p.len() == 2 && p[0] == p[1]) {
                hex = format!("#{}", pairs.iter().map(|p| p[0]).collect::<String>());
            }
        }
        return if upper { hex.to_uppercase() } else { hex };
    }
    let name_len = original.find('(').unwrap_or(original.len());
    let name = original[..name_len].trim();
    let commas = original.contains(',');
    // The original's fourth component is its alpha (colors.ts counts the
    // NUMBER matches: >3 means the literal carried alpha).
    let inner = original[name_len + 1..].trim_end_matches(')');
    let number_count = inner
        .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|part| part.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '.'))
        .count();
    let with_alpha = has_alpha || number_count > 3;
    let parts: Vec<String> = if name.starts_with("hsl") {
        let (h, s, l) = to_hsl(rgba);
        vec![round(h, 0), format!("{}%", round(s, 1)), format!("{}%", round(l, 1))]
    } else {
        vec![rgba.r.round().to_string(), rgba.g.round().to_string(), rgba.b.round().to_string()]
    };
    let a = round(alpha, 2);
    if commas {
        format!("{}({}{})", name, parts.join(", "), if with_alpha { format!(", {a}") } else { String::new() })
    } else {
        format!("{}({}{})", name, parts.join(" "), if with_alpha { format!(" / {a}") } else { String::new() })
    }
}

/// colors.ts/gutter.ts rgbaOf: the swatch color (Hsla, hue a turn)
/// back to the picker's 0-255 channels.
pub fn rgba_of(color: Hsla) -> RgbaValue {
    let (h, s, l, a) = (color.h * 360.0, color.s, color.l, color.a);
    // HSL to RGB (the standard three-segment interpolation).
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match hp.floor() as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    RgbaValue { r: (r1 + m) * 255.0, g: (g1 + m) * 255.0, b: (b1 + m) * 255.0, a }
}

/// The provider over the pane's shared row-marks vector, the
/// diagnostic-marks pattern (gutter.rs GutterLineDecorations): the pane
/// swaps the vector after each refresh, the kit asks for the visible rows
/// every frame.
pub struct ColorPreviewLineDecorations {
    marks: Rc<RefCell<Vec<ColorRowMark>>>,
}

impl ColorPreviewLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<ColorRowMark>>>) -> Self {
        Self { marks }
    }
}

impl LineDecorationProvider for ColorPreviewLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, _cx: &gpui_kit::App) -> Vec<LineDecoration> {
        self.marks
            .borrow()
            .iter()
            .filter(|mark| rows.contains(&mark.row))
            .map(|mark| LineDecoration::new(mark.row).with_gutter_icon(SWATCH_ICON, mark.color))
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_hex_rgb_and_hsl_literals() {
        let text =
            "body { color: #fff; }\ndiv { color: rgb(12, 34, 56) }\np { color: hsl(120, 50%, 40%) }\nno colors\n";
        let found = swatches(text, false);
        assert_eq!(found.len(), 3);
        assert_eq!(&text[found[0].from..found[0].to], "#fff");
        assert_eq!(&text[found[1].from..found[1].to], "rgb(12, 34, 56)");
        assert_eq!(&text[found[2].from..found[2].to], "hsl(120, 50%, 40%)");
        // The white literal's lightness.
        assert!((found[0].color.l - 1.0).abs() < 1e-6);
        // hsl(120) is green: a third of the hue circle.
        assert!((found[2].color.h - 120.0 / 360.0).abs() < 1e-6);
    }

    #[test]
    fn caps_swatches_per_line_and_skips_long_lines() {
        let line = "a: #fff b: #000 c: #123 d: #456 e: #789";
        assert_eq!(swatches(line, false).len(), MAX_SWATCHES);
        let long = format!("x: {:#<2300}", "");
        assert!(swatches(&long, false).is_empty());
    }

    #[test]
    fn row_marks_collapse_per_line() {
        let text = "a: #fff b: #000\nc: rgb(1, 2, 3)\n";
        let found = swatches(text, false);
        let rows = row_marks(text, &found);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].row, 0);
        assert_eq!(rows[1].row, 1);
        // rgb(1,2,3): L = (max+min)/2 = 2/255 in HSL terms.
        assert!((rows[1].color.l - 2.0 / 255.0).abs() < 1e-6, "lightness of rgb(1,2,3): {:?}", rows[1].color);
    }

    #[test]
    fn swatches_keep_the_literal_text() {
        let text = "a: #fff b: #000\nc: rgb(1, 2, 3)\n";
        let found = swatches(text, false);
        assert_eq!(found[0].text, "#fff");
        assert_eq!(found[2].text, "rgb(1, 2, 3)");
    }

    #[test]
    fn hex_stays_hex_in_the_original_shape() {
        let next = RgbaValue { r: 18.0, g: 52.0, b: 86.0, a: 1.0 };
        // colors.ts formatColor: case and length survive.
        assert_eq!(format_color(next, "#1b766c", false), "#123456");
        assert_eq!(format_color(next, "#1B766C", false), "#123456".to_uppercase());
        assert_eq!(format_color(next, "#abc", false), "#123456");
        // A short literal stays short when the new color's channels double.
        let gray = RgbaValue { r: 34.0, g: 34.0, b: 34.0, a: 1.0 };
        assert_eq!(format_color(gray, "#abc", false), "#222");
        // Alpha: an opaque literal gains alpha only when the new color has one.
        let half = RgbaValue { r: 18.0, g: 52.0, b: 86.0, a: 0.5 };
        assert_eq!(format_color(half, "#1b766c", false), "#12345680");
        assert_eq!(format_color(half, "#1b766cdd", false), "#12345680");
        // An alpha literal with an opaque new color keeps its alpha slot
        // with the new (opaque) alpha: colors.ts hex2(rgba[3] * 255).
        assert_eq!(format_color(next, "#1b766cdd", false), "#123456ff");
    }

    #[test]
    fn axaml_hex_is_alpha_first() {
        // bf1b4ce8d: AXAML literals read and write alpha first.
        // #8F00 is #ARGB: alpha 0x8 over red.
        let found = swatches("Fill=\"#8F00\"", true);
        assert_eq!(found[0].text, "#8F00");
        assert!(found[0].argb);
        assert!((found[0].color.a - 136.0 / 255.0).abs() < 1e-6);
        assert_eq!(rgba_of(found[0].color).r, 255.0);
        // #FF2B5797 is #AARRGGBB: opaque, same color as CSS's #2B5797FF.
        let found = swatches("Background=\"#FF2B5797\"", true);
        assert!((found[0].color.a - 1.0).abs() < 1e-6);
        let wide = swatches("x = '#2B5797';", false);
        assert_eq!(rgba_of(found[0].color).b, rgba_of(wide[0].color).b);
        // An opaque six-digit literal carries argb too: adding alpha
        // writes it first (#80112233, not #11223380).
        let half = RgbaValue { r: 18.0, g: 52.0, b: 86.0, a: 0.5 };
        assert_eq!(format_color(half, "#112233", true), "#80112233");
        assert_eq!(format_color(half, "#112233", false), "#11223380");
        // Short shape survives: #ARGB stays four digits.
        let white = RgbaValue { r: 255.0, g: 255.0, b: 255.0, a: 136.0 / 255.0 };
        assert_eq!(format_color(white, "#8FFF", true), "#8FFF");
        // Uppercase and rotation together: alpha rides first, case kept.
        let mauve = RgbaValue { r: 187.0, g: 119.0, b: 221.0, a: 0.5 };
        assert_eq!(format_color(mauve, "#DD1122", true), "#80BB77DD");
        // An opaque six-digit literal with an opaque new color is a plain
        // rewrite, alpha never added (colors.ts hex2 only when had/has).
        let next = RgbaValue { r: 18.0, g: 52.0, b: 86.0, a: 1.0 };
        assert_eq!(format_color(next, "#DD1B76", true), "#123456");
    }

    #[test]
    fn rgb_and_hsl_keep_their_function_shape() {
        let next = RgbaValue { r: 18.0, g: 52.0, b: 86.0, a: 1.0 };
        // The name and separators survive; alpha rides the fourth slot.
        assert_eq!(format_color(next, "rgb(12, 34, 56)", false), "rgb(18, 52, 86)");
        assert_eq!(format_color(next, "rgba(12, 34, 56, 0.5)", false), "rgba(18, 52, 86, 1)");
        let half = RgbaValue { r: 18.0, g: 52.0, b: 86.0, a: 0.5 };
        assert_eq!(format_color(half, "rgb(12, 34, 56)", false), "rgb(18, 52, 86, 0.5)");
        assert_eq!(format_color(next, "rgb(12 34 56)", false), "rgb(18 52 86)");
        assert_eq!(format_color(half, "rgb(12 34 56)", false), "rgb(18 52 86 / 0.5)");
        // hsl: hue and two percentages, round() digit counts.
        assert_eq!(format_color(next, "hsl(120, 50%, 40%)", false), "hsl(210, 65.4%, 20.4%)");
        assert_eq!(format_color(half, "hsla(120, 50%, 40%, 0.5)", false), "hsla(210, 65.4%, 20.4%, 0.5)");
    }

    #[test]
    fn from_hex_and_to_hex_round_trip() {
        // colorPickerValues.ts fromHex/toHex6/toHex8.
        let v = from_hex("#123").unwrap();
        assert_eq!(v, RgbaValue { r: 17.0, g: 34.0, b: 51.0, a: 1.0 });
        assert_eq!(to_hex6(v), "#112233");
        assert_eq!(to_hex8(v), "#112233ff");
        let v = from_hex("#1b766cdd").unwrap();
        assert!((v.a - 221.0 / 255.0).abs() < 1e-6);
        assert_eq!(to_hex8(v), "#1b766cdd");
        assert!(from_hex("#12").is_none());
        assert!(from_hex("nope").is_none());
    }
}
