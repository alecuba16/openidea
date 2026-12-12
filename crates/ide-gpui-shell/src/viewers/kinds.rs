//! Which files open in which viewer: the pure model of
//! `src/features/viewers/fileKinds.ts` + `previewMedia.ts` +
//! `platform/fileTypes.ts`. Extension tables and the associated-app
//! wildcard match are verbatim; `fs_probe` classification
//! (`wantsHexView`) drives the binary arm.

use ide_vfs::FileProbe;
use std::path::Path;

/// The image extensions the viewer shows (fileTypes.ts:11).
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "bmp", "avif"];

/// Maximum media file size loaded into a preview (previewMedia.ts:6):
/// past it the file falls through to the hex view.
pub const MAX_MEDIA_SIZE: u64 = 128 * 1024 * 1024;

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

/// fileTypes.ts:19: an image by extension.
pub fn is_image_path(path: &Path) -> bool {
    IMAGE_EXTENSIONS.contains(&extension(path).as_str())
}

/// fileTypes.ts:20: an SVG source file.
pub fn is_svg_path(path: &Path) -> bool {
    extension(path) == "svg"
}

/// fileKinds.ts:34-37 (RST_EXTENSIONS): an reStructuredText source file
/// under Settings › File Types.
pub fn is_rst_path(path: &Path) -> bool {
    extension(path) == "rst"
}

/// previewMedia.ts:33-44: the media MIME types the media viewer plays.
fn media_mime(path: &Path) -> Option<&'static str> {
    Some(match extension(path).as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "opus" => "audio/opus",
        _ => return None,
    })
}

/// previewMedia.ts:65: a file the media viewer can play.
pub fn is_media_path(path: &Path) -> bool {
    media_mime(path).is_some()
}

/// fileKinds.ts:67: binary content or past the read-only threshold → hex view.
pub fn wants_hex_view(probe: &FileProbe) -> bool {
    probe.binary || probe.too_large
}

/// `*` matches any (possibly empty) run of characters, `?` exactly one
/// (fileTypes.ts wildcardMatch, the same rule ide-language's registry
/// uses). Greedy with a single backtrack point: `*` last tried, the
/// position after it in the name.
fn wildcard_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let (mut star_p, mut star_n) = (usize::MAX, 0);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = pi + 1;
            star_n = ni;
            pi += 1;
        } else if star_p != usize::MAX {
            pi = star_p;
            star_n += 1;
            ni = star_n;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// fileKinds.ts:46-53: the file name matches one of Settings › Editor ›
/// File Types' "opened in associated applications" patterns (`*.xlsx`);
/// Windows and macOS match case-insensitively, Linux verbatim.
pub fn associated_application(path: &Path, patterns: &[String]) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let fold = |s: &str| if cfg!(target_os = "linux") { s.to_string() } else { s.to_lowercase() };
    let folded = fold(name);
    patterns.iter().any(|pattern| wildcard_match(&fold(pattern), &folded))
}

/// The viewer a file opens in, the provider chain of index.ts:160-177 in
/// one probe: images first (a failed launch of an associated application
/// falls through, viewers.associatedApps order 1), media only under the
/// size cap, then binary/too-large files. `None` means the text editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewerKind {
    Image,
    Media,
    Hex { size: u64 },
}

/// The viewer `path` opens in, given its probe. `associated` are the
/// File Types patterns that hand the file to the OS application instead
/// (the TS open handler wins, order 1, and never reaches a viewer).
pub fn viewer_of(path: &Path, probe: &FileProbe, associated: &[String]) -> Option<ViewerKind> {
    if associated_application(path, associated) {
        return None;
    }
    if is_image_path(path) {
        return Some(ViewerKind::Image);
    }
    if is_media_path(path) && probe.size <= MAX_MEDIA_SIZE {
        return Some(ViewerKind::Media);
    }
    if wants_hex_view(probe) {
        return Some(ViewerKind::Hex { size: probe.size });
    }
    None
}

/// fileKinds.ts:71-78: bytes as `B`, `KB`, `MB`... (`v.toFixed(0)` from 100).
pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut v = bytes as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{} {}", if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }, units[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(size: u64, binary: bool, too_large: bool) -> FileProbe {
        FileProbe { size, binary, too_large }
    }

    #[test]
    fn image_and_media_paths() {
        assert!(is_image_path(Path::new("/a/b/photo.PNG")));
        assert!(is_image_path(Path::new("/a/b/icon.svg")));
        assert!(!is_image_path(Path::new("/a/b/script.ts")));
        assert!(is_svg_path(Path::new("/a/b/diagram.SVG")));
        assert!(is_media_path(Path::new("/a/b/clip.mp4")));
        assert!(is_media_path(Path::new("/a/b/tone.flac")));
        assert!(!is_media_path(Path::new("/a/b/tone.txt")));
    }

    #[test]
    fn associated_applications_win_over_viewers() {
        let patterns = vec!["*.xlsx".into()];
        assert_eq!(viewer_of(Path::new("/a/b/sheet.xlsx"), &probe(10, true, false), &patterns), None);
        // No pattern: a binary file falls through to the hex view.
        assert_eq!(
            viewer_of(Path::new("/a/b/blob.bin"), &probe(10, true, false), &patterns),
            Some(ViewerKind::Hex { size: 10 })
        );
    }

    #[test]
    fn media_past_the_cap_falls_to_hex() {
        let big = MAX_MEDIA_SIZE + 1;
        assert_eq!(
            viewer_of(Path::new("/a/b/movie.mp4"), &probe(big, false, true), &[]),
            Some(ViewerKind::Hex { size: big })
        );
        assert_eq!(viewer_of(Path::new("/a/b/movie.mp4"), &probe(1024, false, false), &[]), Some(ViewerKind::Media));
    }

    #[test]
    fn text_files_stay_in_the_editor() {
        assert_eq!(viewer_of(Path::new("/a/b/main.rs"), &probe(120, false, false), &[]), None);
        assert!(!wants_hex_view(&probe(10_000, false, false)));
        assert!(wants_hex_view(&probe(10_000, true, false)));
        assert!(wants_hex_view(&probe(10_000, false, true)));
    }

    #[test]
    fn wildcard_patterns_match_like_file_types() {
        // Windows and macOS match case-insensitively, Linux verbatim (fileKinds.ts:55).
        let (upper, lower) = if cfg!(target_os = "linux") {
            ("/a/b/data.xlsx", "/a/b/data.xlsx")
        } else {
            ("/a/b/data.XLSX", "/a/b/data.xlsx")
        };
        assert!(associated_application(Path::new(upper), &["*.xlsx".into()]));
        assert!(associated_application(Path::new(lower), &["*.xlsx".into()]));
        assert!(associated_application(Path::new("/a/b/?eadme.md"), &["?eadme.md".into()]));
        assert!(!associated_application(Path::new("/a/b/myxlsx"), &["*.xlsx".into()]));
        assert!(!associated_application(Path::new("/a/b/a.xlsx.bak"), &["*.xlsx".into()]));
    }

    #[test]
    fn sizes_format_like_the_reference() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(150 * 1024 * 1024), "150 MB");
        assert_eq!(format_size(99 * 1024), "99.0 KB");
        assert_eq!(format_size(120 * 1024), "120 KB");
    }
}
