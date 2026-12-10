//! Roslyn applies a changed `.editorconfig` at once, but reads a new one (as a severity quick fix
//! creates) only when a project reloads. It also writes XML documentation comment stubs, through
//! the Visual Studio protocol extension `textDocument/_vs_onAutoInsert`.

use crate::{DEFAULT_TIMEOUT, LspManager};
use ide_core::{DocId, IdeResult, OutlineItem, Pos, SymbolKind, TextEdit};
use lsp_types as lsp;
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;

pub(crate) const NAME: &str = "roslyn-language-server";

#[derive(Deserialize)]
struct AutoInsert {
    #[serde(rename = "_vs_textEdit")]
    edit: lsp::TextEdit,
}

impl LspManager {
    /// The stub for the `///` that ends at `pos`, from the declaration below it: a snippet with
    /// `$0` where the caret goes. `None` when there is nothing to document or it already is.
    pub async fn doc_comment_stub(
        &self,
        doc: DocId,
        pos: Pos,
        tab_size: u32,
        insert_spaces: bool,
    ) -> IdeResult<Option<TextEdit>> {
        let (snap, targets) =
            self.doc_targets(doc, "documentation comments", |c| c.has("_vs_onAutoInsertProvider")).await?;
        let t = &targets[0];
        let params = json!({
            "_vs_textDocument": snap.ident(),
            "_vs_position": snap.position(t, pos),
            "_vs_ch": "/",
            "_vs_options": { "tabSize": tab_size, "insertSpaces": insert_spaces },
        });
        let reply: Option<AutoInsert> =
            self.call(t, "textDocument/_vs_onAutoInsert", params, None, DEFAULT_TIMEOUT).await?;
        let Some(reply) = reply else { return Ok(None) };
        let mut edit = self.conv(t.enc()).text_edit(&snap.path, reply.edit);
        // Roslyn writes `<summary>` alone for a property; its symbols say that this is one.
        let summary_only = !["<param ", "<typeparam ", "<returns>"].iter().any(|tag| edit.new_text.contains(tag));
        if summary_only
            && let Ok(Some(symbols)) = self.document_symbols(doc).await
            && next_symbol(&symbols, pos).is_some_and(|s| s.kind == SymbolKind::Property)
        {
            add_value_tag(&mut edit.new_text);
        }
        Ok(Some(edit))
    }
}

/// The declaration named first after `pos`: the one a comment ending there documents.
fn next_symbol(items: &[OutlineItem], pos: Pos) -> Option<&OutlineItem> {
    items
        .iter()
        .flat_map(|s| [Some(s).filter(|s| s.selection_range.start >= pos), next_symbol(&s.children, pos)])
        .flatten()
        .min_by_key(|s| s.selection_range.start)
}

/// `/// <value></value>` below the summary, indented like it.
fn add_value_tag(stub: &mut String) {
    const END: &str = "</summary>";
    let Some(end) = stub.find(END) else { return };
    let line = &stub[stub[..end].rfind('\n').map_or(0, |i| i + 1)..end];
    let Some((indent, _)) = line.split_once("///") else { return };
    let tag = format!("\n{indent}/// <value></value>");
    stub.insert_str(end + END.len(), &tag);
}

/// The projects to report as changed for the `.editorconfig` files among `created`.
pub(crate) fn projects_under_new_editorconfigs(created: &[PathBuf]) -> Vec<PathBuf> {
    created
        .iter()
        .filter(|p| p.file_name().is_some_and(|n| n == ".editorconfig"))
        .filter_map(|p| p.parent())
        .flat_map(|dir| ignore::WalkBuilder::new(dir).build().flatten())
        .map(ignore::DirEntry::into_path)
        .filter(|p| p.extension().is_some_and(|x| x == "csproj" || x == "vbproj"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_editorconfig_reloads_the_projects_below_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(root.join("a/A.csproj"), "").unwrap();
        std::fs::write(root.join("a/A.cs"), "").unwrap();
        assert_eq!(projects_under_new_editorconfigs(&[root.join(".editorconfig")]), [root.join("a/A.csproj")]);
        assert!(projects_under_new_editorconfigs(&[root.join("a/A.cs")]).is_empty());
    }

    #[test]
    fn the_first_declaration_after_the_caret_is_the_documented_one() {
        let items = |(start, kind): (u32, SymbolKind)| OutlineItem {
            name: format!("s{start}"),
            detail: None,
            kind,
            range: Default::default(),
            selection_range: ide_core::Range::new(Pos::new(start, 0), Pos::new(start, 4)),
            children: Vec::new(),
            visibility: None,
            implements: None,
            self_type: None,
        };
        let symbols = vec![items((0, SymbolKind::Method)), items((4, SymbolKind::Property))];
        let next = next_symbol(&symbols, Pos::new(1, 0)).unwrap();
        assert_eq!(next.selection_range.start.line, 4);
        assert_eq!(next.kind, SymbolKind::Property);
        assert!(next_symbol(&symbols, Pos::new(9, 0)).is_none());
    }

    #[test]
    fn the_value_tag_sits_below_the_summary_indented_like_it() {
        // add_value_tag: the summary line's indent carries the tag.
        let mut stub = String::from(" <summary>\n    /// $0\n    /// </summary>\n    /// <returns></returns>");
        add_value_tag(&mut stub);
        assert_eq!(
            stub,
            " <summary>\n    /// $0\n    /// </summary>\n    /// <value></value>\n    /// <returns></returns>"
        );
        // No summary: the stub is left alone.
        let mut plain = String::from("/// <returns></returns>");
        add_value_tag(&mut plain);
        assert_eq!(plain, "/// <returns></returns>");
    }
}
