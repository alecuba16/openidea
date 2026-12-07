//! Bookmarks (F3, search/index.ts:544 + bookmarks/store.ts): the pure list
//! model the shell owns. Line bookmarks only this round: path, 0-based line
//! (IPC coordinates), the line's text for the label. Mnemonics, named lists
//! and file/folder bookmarks are the store's later lanes.

pub mod window;

use std::path::{Path, PathBuf};

/// One line bookmark, store.ts Bookmark minus the React-only fields. The
/// line is 0-based (IPC); the gutter shows it +1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub path: PathBuf,
    /// 0-based line.
    pub line: u32,
    /// The line's text when the bookmark was set, store.ts's clip rule:
    /// trimmed, at most 200 chars.
    pub text: String,
}

/// The label the picker and the tool window row show, store.ts bookmarkLabel:
/// the line's text, trimmed; an empty line shows honestly empty.
pub fn bookmark_label(bookmark: &Bookmark) -> &str {
    bookmark.text.trim()
}

/// store.ts clip: trim and cap at 200 characters.
pub fn clip(text: &str) -> String {
    text.trim().chars().take(200).collect()
}

/// The whole list, sorted like the reference keeps it: path, then line
/// (store.ts sortBookmarks).
pub fn sort_bookmarks(list: Vec<Bookmark>) -> Vec<Bookmark> {
    let mut sorted = list;
    sorted.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    sorted
}

/// store.ts hasBookmark.
pub fn has_bookmark(list: &[Bookmark], path: &Path, line: u32) -> bool {
    list.iter().any(|b| b.path == path && b.line == line)
}

/// store.ts toggleBookmark: the line's bookmark is removed when present,
/// else added (with the clipped line text) and the list re-sorted.
pub fn toggle_bookmark(list: &[Bookmark], path: &Path, line: u32, text: &str) -> Vec<Bookmark> {
    if has_bookmark(list, path, line) {
        let mut kept = list.to_vec();
        kept.retain(|b| !(b.path == path && b.line == line));
        kept
    } else {
        let mut next = list.to_vec();
        next.push(Bookmark { path: path.to_path_buf(), line, text: clip(text) });
        sort_bookmarks(next)
    }
}

/// The bookmarks of one file, by line — the gutter's marks (bookmarks/gutter.ts
/// fileBookmarks).
pub fn for_doc<'a>(list: &'a [Bookmark], path: &Path) -> Vec<&'a Bookmark> {
    list.iter().filter(|b| b.path == path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bm(path: &str, line: u32) -> Bookmark {
        Bookmark { path: PathBuf::from(path), line, text: format!("line {line}") }
    }

    #[test]
    fn toggle_adds_then_removes() {
        let list = toggle_bookmark(&[], Path::new("a.rs"), 4, "  let x = 1;  ");
        assert_eq!(list, vec![Bookmark { path: PathBuf::from("a.rs"), line: 4, text: "let x = 1;".into() }]);
        let list = toggle_bookmark(&list, Path::new("a.rs"), 4, "let x = 1;");
        assert!(list.is_empty(), "the second toggle removes it");
    }

    #[test]
    fn a_different_line_keeps_both() {
        let list = toggle_bookmark(&[], Path::new("a.rs"), 1, "one");
        let list = toggle_bookmark(&list, Path::new("a.rs"), 2, "two");
        assert_eq!(list.len(), 2);
        assert!(has_bookmark(&list, Path::new("a.rs"), 1));
        assert!(has_bookmark(&list, Path::new("a.rs"), 2));
    }

    #[test]
    fn the_list_stays_sorted_by_path_then_line() {
        // sortBookmarks: path.localeCompare || line.
        let mut list = toggle_bookmark(&[], Path::new("b.rs"), 1, "b1");
        list = toggle_bookmark(&list, Path::new("a.rs"), 9, "a9");
        list = toggle_bookmark(&list, Path::new("a.rs"), 3, "a3");
        let lines: Vec<(String, u32)> = list.iter().map(|b| (b.path.to_string_lossy().into_owned(), b.line)).collect();
        assert_eq!(lines, vec![("a.rs".into(), 3), ("a.rs".into(), 9), ("b.rs".into(), 1)]);
    }

    #[test]
    fn clip_trims_and_caps_at_200_chars() {
        assert_eq!(clip("  hello  "), "hello");
        let long = "x".repeat(500);
        assert_eq!(clip(&long).chars().count(), 200);
    }

    #[test]
    fn for_doc_filters_by_path() {
        let list = vec![bm("a.rs", 1), bm("b.rs", 2), bm("a.rs", 5)];
        let a = for_doc(&list, Path::new("a.rs"));
        assert_eq!(a.len(), 2);
        assert!(a.iter().all(|b| b.path == Path::new("a.rs")));
        assert!(for_doc(&list, Path::new("c.rs")).is_empty());
    }

    #[test]
    fn the_label_is_the_trimmed_text() {
        let b = Bookmark { path: PathBuf::from("a.rs"), line: 0, text: "  fn main()  ".into() };
        assert_eq!(bookmark_label(&b), "fn main()");
    }
}
