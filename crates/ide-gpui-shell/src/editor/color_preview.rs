//! colorPreview.gutter (features/color-preview): a swatch in the gutter's
//! icon column for each color literal of a line, painted in the literal's
//! own color. The TS resolves `var()` usages against the project's CSS and
//! opens a picker on click; the port has no CSS custom-property index or
//! picker surface yet, so only the literals paint (colors.ts findColors'
//! hex / rgb() / rgba() / hsl() / hsla() forms, MAX_SWATCHES per line) and
//! clicks carry no meaning - declared gap, gutter.rs's diagnostic-marks
//! pattern.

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
/// MAX_SWATCHES per line and none on lines past MAX_LINE. Pure,
/// unit-tested below.
pub fn swatches(text: &str) -> Vec<ColorSwatch> {
    let mut out = Vec::new();
    let mut line_start = 0usize;
    for line in text.split_inclusive('\n') {
        if line.len() <= MAX_LINE {
            let mut found = 0;
            let mut idx = 0usize;
            while found < MAX_SWATCHES {
                let Some((at, len, color)) = literal_at(&line[idx..]) else { break };
                let from = line_start + idx + at;
                out.push(ColorSwatch { from, to: from + len, color });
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
fn literal_at(s: &str) -> Option<(usize, usize, Hsla)> {
    if let Some((i, _)) = s.char_indices().find(|(_, c)| *c == '#')
        && let Some((len, color)) = hex_at(&s[i..])
    {
        return Some((i, len, color));
    }
    ["rgb(", "rgba(", "hsl(", "hsla("]
        .iter()
        .find_map(|f| s.find(f).and_then(|at| func_at(s, at).map(|(len, color)| (at, len, color))))
}

/// A `#rgb` / `#rrggbb` / `#rrggbbaa` literal at the start of `s`.
fn hex_at(s: &str) -> Option<(usize, Hsla)> {
    let digits: String = s[1..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    let channel = |from: usize, to: usize| u8::from_str_radix(&digits[from..to], 16).ok();
    match digits.len() {
        3 => {
            let r = channel(0, 1)? * 17;
            let g = channel(1, 2)? * 17;
            let b = channel(2, 3)? * 17;
            Some((4, rgba(r as f32, g as f32, b as f32, 1.0)))
        }
        6 => {
            let r = channel(0, 2)?;
            let g = channel(2, 4)?;
            let b = channel(4, 6)?;
            Some((7, rgba(r as f32, g as f32, b as f32, 1.0)))
        }
        8 => {
            let r = channel(0, 2)?;
            let g = channel(2, 4)?;
            let b = channel(4, 6)?;
            let a = channel(6, 8)?;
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
        let found = swatches(text);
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
        assert_eq!(swatches(line).len(), MAX_SWATCHES);
        let long = format!("x: {:#<2300}", "");
        assert!(swatches(&long).is_empty());
    }

    #[test]
    fn row_marks_collapse_per_line() {
        let text = "a: #fff b: #000\nc: rgb(1, 2, 3)\n";
        let found = swatches(text);
        let rows = row_marks(text, &found);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].row, 0);
        assert_eq!(rows[1].row, 1);
        // rgb(1,2,3): L = (max+min)/2 = 2/255 in HSL terms.
        assert!((rows[1].color.l - 2.0 / 255.0).abs() < 1e-6, "lightness of rgb(1,2,3): {:?}", rows[1].color);
    }
}
