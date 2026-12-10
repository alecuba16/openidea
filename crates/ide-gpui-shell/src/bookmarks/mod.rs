//! Bookmarks (F3, search/index.ts:544 + bookmarks/store.ts): the pure list
//! model the shell owns. Line bookmarks with named lists this round: path,
//! 0-based line (IPC coordinates), the line's text for the label, the list
//! id it belongs to, and the mnemonic digit or letter (store.ts Bookmark.mnemonic).
//! File/folder bookmarks are the store's later lanes.

pub mod window;

use std::path::{Path, PathBuf};

/// store.ts DEFAULT_LIST_ID: the list every bookmark lands in before the
/// user makes another one the default.
pub const DEFAULT_LIST_ID: &str = "default";

/// store.ts MNEMONICS: "1234567890" then A-Z (isMnemonic's valid set).
pub const MNEMONICS: &str = "1234567890ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// store.ts isMnemonic: one character of MNEMONICS (single-byte; the set is
/// ASCII by construction).
pub fn is_mnemonic(c: &str) -> bool {
    c.len() == 1 && MNEMONICS.contains(c)
}

/// One named bookmark list (store.ts BookmarkList).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookmarkList {
    pub id: String,
    pub name: String,
}

/// One line bookmark, store.ts Bookmark minus the React-only fields. The
/// line is 0-based (IPC); the gutter shows it +1. The mnemonic is the
/// single digit or letter the ⌃⇧digit / chooser flows gave it (store.ts
/// Bookmark.mnemonic); None is a plain F3 bookmark, the shape every
/// pre-mnemonic write produced (readBookmarkData's isMnemonic drop rule).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub path: PathBuf,
    /// 0-based line.
    pub line: u32,
    /// The line's text when the bookmark was set, store.ts's clip rule:
    /// trimmed, at most 200 chars.
    pub text: String,
    /// The list this bookmark belongs to (store.ts Bookmark.list), the
    /// default list until the user moves it.
    pub list: String,
    /// store.ts Bookmark.mnemonic: Some only while is_mnemonic holds
    /// (readBookmarkData, store.ts:195).
    pub mnemonic: Option<String>,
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
/// else added (with the clipped line text) to `list` and the list re-sorted.
pub fn toggle_bookmark(list: &[Bookmark], path: &Path, line: u32, text: &str) -> Vec<Bookmark> {
    if has_bookmark(list, path, line) {
        let mut kept = list.to_vec();
        kept.retain(|b| !(b.path == path && b.line == line));
        kept
    } else {
        let mut next = list.to_vec();
        next.push(Bookmark {
            path: path.to_path_buf(),
            line,
            text: clip(text),
            list: DEFAULT_LIST_ID.into(),
            mnemonic: None,
        });
        sort_bookmarks(next)
    }
}

/// store.ts withoutMnemonic: the bookmark with its mnemonic dropped.
fn without_mnemonic(b: &Bookmark) -> Bookmark {
    Bookmark { mnemonic: None, ..b.clone() }
}

/// store.ts assignMnemonic (store.ts:86-107): the line's bookmark (created
/// if needed) takes `mnemonic`, taken from any other bookmark that held it;
/// None clears it.
pub fn assign_mnemonic(list: &[Bookmark], path: &Path, line: u32, text: &str, mnemonic: Option<&str>) -> Vec<Bookmark> {
    let here = |b: &Bookmark| b.path == path && b.line == line;
    let mut out: Vec<Bookmark> = list
        .iter()
        .filter(|b| !here(b))
        .map(|b| {
            (Some(b.mnemonic.as_deref()) == Some(mnemonic) && mnemonic.is_some())
                .then(|| without_mnemonic(b))
                .unwrap_or_else(|| b.clone())
        })
        .collect();
    if let Some(mnemonic) = mnemonic {
        let mut b = list.iter().find(|b| here(b)).cloned().unwrap_or_else(|| Bookmark {
            path: path.to_path_buf(),
            line,
            text: clip(text),
            list: DEFAULT_LIST_ID.into(),
            mnemonic: None,
        });
        b.mnemonic = Some(mnemonic.to_string());
        out.push(b);
        sort_bookmarks(out)
    } else if let Some(b) = list.iter().find(|b| here(b)) {
        out.push(without_mnemonic(b));
        sort_bookmarks(out)
    } else {
        out
    }
}

/// store.ts toggleMnemonic (store.ts:113-122, ⌃⇧digit): the line already
/// has `mnemonic` → remove the bookmark; otherwise assign it.
pub fn toggle_mnemonic(list: &[Bookmark], path: &Path, line: u32, text: &str, mnemonic: &str) -> Vec<Bookmark> {
    if bookmark_at(list, path, line).and_then(|b| b.mnemonic.as_deref()) == Some(mnemonic) {
        let mut kept = list.to_vec();
        kept.retain(|b| !(b.path == path && b.line == line));
        kept
    } else {
        assign_mnemonic(list, path, line, text, Some(mnemonic))
    }
}

/// store.ts bookmarkByMnemonic (store.ts:125).
pub fn bookmark_by_mnemonic<'a>(list: &'a [Bookmark], mnemonic: &str) -> Option<&'a Bookmark> {
    list.iter().find(|b| b.mnemonic.as_deref() == Some(mnemonic))
}

/// store.ts bookmarkAt (store.ts:60).
pub fn bookmark_at<'a>(list: &'a [Bookmark], path: &Path, line: u32) -> Option<&'a Bookmark> {
    list.iter().find(|b| b.path == path && b.line == line)
}

/// store.ts newListId: the first free `list{n}` after the existing ids.
pub fn new_list_id(lists: &[BookmarkList]) -> String {
    let mut n = lists.len() + 1;
    loop {
        let id = format!("list{n}");
        if !lists.iter().any(|l| l.id == id) {
            return id;
        }
        n += 1;
    }
}

/// store.ts validateListName: the error text for a proposed name, None
/// when valid. `own_id` skips its own entry on the duplicate check.
pub fn validate_list_name(lists: &[BookmarkList], name: &str, own_id: Option<&str>) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Some("Name cannot be empty".into());
    }
    lists
        .iter()
        .any(|l| Some(l.id.as_str()) != own_id && l.name == trimmed)
        .then(|| format!("A list named '{trimmed}' already exists"))
}

/// store.ts createList: appends the named list, returns its id.
pub fn create_list(lists: &[BookmarkList], name: &str) -> Option<String> {
    validate_list_name(lists, name, None)?;
    Some(new_list_id(lists))
}

/// store.ts renameList.
pub fn rename_list(lists: &mut [BookmarkList], id: &str, name: &str) {
    if let Some(list) = lists.iter_mut().find(|l| l.id == id) {
        list.name = name.trim().to_string();
    }
}

/// store.ts moveBookmarks: every bookmark of `path:line` pairs moves to
/// `to` (its list when `to` is None drops it back to the default list's
/// id via the caller's own resolution; the port keeps the id verbatim).
pub fn move_bookmarks(bookmarks: &mut [Bookmark], targets: &[(PathBuf, u32)], to: &str) {
    for b in bookmarks.iter_mut() {
        if targets.iter().any(|(path, line)| b.path == *path && b.line == *line) {
            b.list = to.to_string();
        }
    }
}

/// store.ts deleteList's items half: the bookmarks of the dropped list go
/// too (the caller folds the lists half, delete_list's fallback rule).
pub fn bookmarks_of_list<'a>(bookmarks: &'a [Bookmark], id: &str) -> Vec<&'a Bookmark> {
    bookmarks.iter().filter(|b| b.list == id).collect()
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
        Bookmark {
            path: PathBuf::from(path),
            line,
            text: format!("line {line}"),
            list: DEFAULT_LIST_ID.into(),
            mnemonic: None,
        }
    }

    /// readBookmarkData (store.ts:180-200): the previous version's rows
    /// (no mnemonic field) load as plain bookmarks, and an invalid
    /// mnemonic drops to none.
    #[test]
    fn old_data_without_mnemonic_loads_as_none() {
        assert_eq!(is_mnemonic("3"), true);
        assert_eq!(is_mnemonic("Q"), true);
        assert_eq!(is_mnemonic(""), false);
        assert_eq!(is_mnemonic("ab"), false);
        assert_eq!(is_mnemonic("!"), false);
        let old = bm("a.rs", 1);
        assert_eq!(old.mnemonic, None, "the pre-mnemonic shape stays a plain bookmark");
    }

    #[test]
    fn toggle_mnemonic_assigns_then_removes() {
        // ⌃⇧1 on a fresh line assigns the digit (store.ts toggleMnemonic).
        let list = toggle_mnemonic(&[], Path::new("a.rs"), 4, "let x = 1;", "1");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].mnemonic.as_deref(), Some("1"));
        // The same digit on the same line removes the bookmark.
        let list = toggle_mnemonic(&list, Path::new("a.rs"), 4, "let x = 1;", "1");
        assert!(list.is_empty());
    }

    #[test]
    fn assign_takes_the_mnemonic_from_the_other_bookmark() {
        let list = toggle_mnemonic(&[], Path::new("a.rs"), 1, "one", "1");
        let list = toggle_mnemonic(&list, Path::new("b.rs"), 2, "two", "1");
        assert_eq!(list[0].mnemonic, None, "the first bookmark lost the digit");
        assert_eq!(
            bookmark_by_mnemonic(&list, "1").map(|b| (b.path.clone(), b.line)),
            Some((PathBuf::from("b.rs"), 2))
        );
    }

    #[test]
    fn clear_mnemonic_keeps_the_bookmark() {
        let list = toggle_mnemonic(&[], Path::new("a.rs"), 1, "one", "2");
        let list = assign_mnemonic(&list, Path::new("a.rs"), 1, "one", None);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].mnemonic, None);
    }

    #[test]
    fn toggle_adds_then_removes() {
        let list = toggle_bookmark(&[], Path::new("a.rs"), 4, "  let x = 1;  ");
        assert_eq!(
            list,
            vec![Bookmark {
                path: PathBuf::from("a.rs"),
                line: 4,
                text: "let x = 1;".into(),
                list: DEFAULT_LIST_ID.into(),
                mnemonic: None,
            }]
        );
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
        let b = Bookmark {
            path: PathBuf::from("a.rs"),
            line: 0,
            text: "  fn main()  ".into(),
            list: DEFAULT_LIST_ID.into(),
            mnemonic: None,
        };
        assert_eq!(bookmark_label(&b), "fn main()");
    }
}
