//! The blame annotate column (blame.ts), the census row E1's surface: a
//! gutter lane left of the line numbers fed through the vendored editor's
//! `GutterAnnotation` API. One row per line: the commit's tint as the lane
//! background, `date author` as the label (the TS default columns). The
//! shell reuses the pane's blame model (`blame_lines`), so the strip and
//! the popup keep working as before; only the paint moves into the editor.

use crate::theme::IslandsTheme;
use gpui_kit::component::input::GutterAnnotation;
use gpui_kit::gpui::{Hsla, hsla};
use ide_vcs::BlameLine;

/// blame.ts BLAME_PALETTE: the nine project hues, in the order the TS lists
/// them. The values are tokens.css's --project-color-N (the `-end` variants
/// are gradients the TS never uses here), so each theme reads the same hues.
const BLAME_PALETTE: [Hsla; 9] = [
    hsla(0.610517, 0.8618, 0.5745, 1.), // --project-color-5
    hsla(0.740050, 0.6837, 0.6157, 1.), // --project-color-7
    hsla(0.550667, 0.5144, 0.4765, 1.), // --project-color-4
    hsla(0.480315, 0.6382, 0.3902, 1.), // --project-color-8
    hsla(0.910569, 0.5279, 0.5431, 1.), // --project-color-6
    hsla(0.061151, 0.6915, 0.6059, 1.), // --project-color-1
    hsla(0.127137, 0.7959, 0.3843, 1.), // --project-color-2
    hsla(0.346154, 0.3223, 0.5255, 1.), // --project-color-9
    hsla(0.171171, 0.2937, 0.4941, 1.), // --project-color-3
];

/// blame.ts TINT_STRENGTH (40): the palette hue blended over the editor
/// gutter background per line, one strength for every commit.
const TINT_STRENGTH: f32 = 0.4;

/// color-mix(in srgb, a p%, b): `a`'s channels over `b`'s, `frac` of a.
fn mix(a: Hsla, b: Hsla, frac: f32) -> Hsla {
    Hsla {
        h: a.h + (b.h - a.h) * frac,
        s: a.s + (b.s - a.s) * frac,
        l: a.l + (b.l - a.l) * frac,
        a: a.a + (b.a - a.a) * frac,
    }
}

/// blame.ts tinted(): the palette hue blended over the gutter at
/// TINT_STRENGTH.
fn tinted(hue: Hsla, gutter: Hsla) -> Hsla {
    mix(hue, gutter, TINT_STRENGTH)
}

/// blame.ts commitBackgrounds: each distinct commit ordered oldest to
/// newest (time then commit id as the tiebreak) takes a palette colour,
/// interpolated between neighbours, then blended over the gutter. Pure,
/// unit-tested the same way as the TS. Uncommitted lines get no entry.
pub fn commit_backgrounds(lines: &[BlameLine], gutter: Hsla) -> Vec<(String, Hsla)> {
    let mut unique: Vec<(String, f64)> = Vec::new();
    for line in lines {
        if crate::vcs::blame::is_uncommitted(line) {
            continue;
        }
        match unique.iter_mut().find(|(commit, _)| commit == &line.commit) {
            Some(entry) => entry.1 = entry.1.max(line.time_ms),
            None => unique.push((line.commit.clone(), line.time_ms)),
        }
    }
    unique.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.cmp(&b.0)));
    let count = unique.len();
    unique
        .into_iter()
        .enumerate()
        .map(|(rank, (commit, _))| {
            if count <= 1 {
                return (commit, tinted(BLAME_PALETTE[0], gutter));
            }
            let t = rank as f32 / (count - 1) as f32;
            let scaled = t * (BLAME_PALETTE.len() - 1) as f32;
            let idx = scaled.floor() as usize;
            let frac = ((scaled - idx as f32) * 100.).round() / 100.;
            let hue = if frac == 0.0 || idx >= BLAME_PALETTE.len() - 1 {
                BLAME_PALETTE[idx.min(BLAME_PALETTE.len() - 1)]
            } else {
                mix(BLAME_PALETTE[idx + 1], BLAME_PALETTE[idx], frac)
            };
            (commit, tinted(hue, gutter))
        })
        .collect()
}

/// blame.ts shortAuthorName's lastName default: the last space-separated
/// part of the name, the `<email>` form collapsed first (an `<email>` alone
/// splits its local part on delimiters and capitalizes). Plain data,
/// unit-tested like the TS.
pub fn short_author_name(author: &str) -> String {
    let raw = author.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut from_email = false;
    let mut name = if let (Some(lt), Some(at), Some(gt)) = (raw.find('<'), raw.find('@'), raw.find('>')) {
        if lt < at && at < gt {
            let email = raw[lt + 1..gt].trim();
            let around = [raw[..lt].trim(), raw[gt + 1..].trim()]
                .into_iter()
                .filter(|p: &&str| !p.is_empty())
                .collect::<Vec<&str>>()
                .join(" ");
            from_email = around.is_empty();
            if around.is_empty() { email.to_owned() } else { around }
        } else {
            raw.clone()
        }
    } else {
        raw.clone()
    };
    if let Some(at) = name.find('@')
        && at > 0
        && !name.contains(' ')
    {
        from_email = true;
        name = name[..at]
            .split(|c: char| c.is_ascii_punctuation())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
    }
    let parts: Vec<&str> = name.split(' ').filter(|p| !p.trim().is_empty()).collect();
    if parts.is_empty() {
        return author.to_owned();
    }
    let mut picked = parts[parts.len() - 1].to_owned();
    if from_email
        && let Some(first) = picked.chars().next()
        && first.is_lowercase()
    {
        let mut upper = first.to_uppercase().collect::<String>();
        upper.push_str(&picked[first.len_utf8()..]);
        picked = upper;
    }
    picked
}

/// The annotation rows for the file (blame.ts build(): one marker per line,
/// the label cached per commit). `today` / `yesterday` arrive pre-localized
/// from the catalog (formatPrettyDay's pretty buckets); older dates keep
/// format_date's short shape. Uncommitted lines carry the spacer's empty
/// label and no background. Pure, unit-tested the same way as the TS.
pub fn annotation_rows(
    lines: &[BlameLine],
    today: &str,
    yesterday: &str,
    theme: &IslandsTheme,
) -> Vec<GutterAnnotation> {
    let gutter = theme.palette.bg_editor;
    let backgrounds: std::collections::HashMap<String, Hsla> = commit_backgrounds(lines, gutter).into_iter().collect();
    let mut labels: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let now_days = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
        / 86_400_000.0) as i64;
    lines
        .iter()
        .enumerate()
        .map(|(row, line)| {
            if crate::vcs::blame::is_uncommitted(line) {
                return GutterAnnotation::new(row);
            }
            let label = labels
                .entry(line.commit.clone())
                .or_insert_with(|| {
                    let line_days = (line.time_ms / 86_400_000.0) as i64;
                    let date = match now_days - line_days {
                        0 => today.to_owned(),
                        1 => yesterday.to_owned(),
                        _ => crate::history::format_date(line.time_ms),
                    };
                    let author = short_author_name(&line.author);
                    if author.is_empty() { date } else { format!("{date} {author}") }
                })
                .clone();
            let mut annotation = GutterAnnotation::new(row).with_label(label);
            if let Some(background) = backgrounds.get(&line.commit) {
                annotation = annotation.with_background(*background);
            }
            annotation
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::gpui::hsla;

    fn line(commit: &str, time_ms: f64, author: &str) -> BlameLine {
        BlameLine {
            commit: commit.to_owned(),
            author: author.to_owned(),
            time_ms,
            summary: String::new(),
            origin_path: None,
            origin_line: None,
        }
    }

    fn gutter() -> Hsla {
        hsla(0., 0., 0.1, 1.)
    }

    #[test]
    fn commit_backgrounds_orders_oldest_first_and_skips_uncommitted() {
        let lines = [
            line("0000000000000000000000000000000000000000", 3.0, "You"),
            line("new", 200.0, "A"),
            line("old", 100.0, "B"),
            line("new", 250.0, "A"),
        ];
        let out = commit_backgrounds(&lines, gutter());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].0, "old");
        assert_eq!(out[1].0, "new");
        // A single commit takes the first palette hue over the gutter.
        let one = commit_backgrounds(&[line("only", 5.0, "A")], gutter());
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].1, mix(BLAME_PALETTE[0], gutter(), TINT_STRENGTH));
    }

    #[test]
    fn commit_backgrounds_count_two_splits_the_palette() {
        let lines = [line("old", 100.0, "A"), line("new", 200.0, "B")];
        let out = commit_backgrounds(&lines, gutter());
        // t=0 and t=1 land on the palette ends, both tinted over the gutter.
        assert_eq!(out[0].1, tinted(BLAME_PALETTE[0], gutter()));
        assert_eq!(out[1].1, tinted(BLAME_PALETTE[BLAME_PALETTE.len() - 1], gutter()));
        // Distinct commits, distinct tints.
        assert_ne!(out[0].1, out[1].1);
    }

    #[test]
    fn short_author_name_takes_the_last_name() {
        assert_eq!(short_author_name("Ada Lovelace"), "Lovelace");
        // "Vasya <vasya.pupkin@example.com> Pupkin" → "Vasya Pupkin" → last.
        assert_eq!(short_author_name("Vasya <vasya.pupkin@example.com> Pupkin"), "Pupkin");
        // A bare email's local part splits and capitalizes ("vasya.pupkin"
        // → parts, last picked, capitalized).
        assert_eq!(short_author_name("vasya.pupkin@example.com"), "Pupkin");
        assert_eq!(short_author_name("vasya@example.com"), "Vasya");
        assert_eq!(short_author_name(""), "");
    }
}
