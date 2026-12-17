//! Selectable Markdown preview and optional block editing for host-owned documents.
use crate::SurfacePalette;
use nsh_base::{TextViewClasses, TextViewElement, TextViewStyles, text_view::PartStyle};
use nsh_core::{
    element::{Style, StyleRefinement},
    prelude::{SharedString, Styled},
};

const H1: &str = "text-2xl font-semibold";
const H2: &str = "text-xl font-semibold";
const H3: &str = "text-lg font-semibold";
const PARAGRAPH: &str = "leading-relaxed";
const QUOTE: &str = "border-l-2 pl-3 italic";
const CODE_BLOCK: &str = "font-mono text-sm rounded-md px-3 py-2";
const CODE: &str = "font-mono text-sm rounded px-1";
const RULE: &str = "h-px my-2";
const CELL: &str = "px-3 py-2";
const HEADER: &str = "px-3 py-2 font-semibold";

/// Reading typography shared with the block editor.
pub fn preview_classes() -> TextViewClasses {
    TextViewClasses {
        root: Some("gap-3".into()),
        paragraph: Some(PARAGRAPH.into()),
        heading1: Some(H1.into()),
        heading2: Some(H2.into()),
        heading3: Some(H3.into()),
        heading4: Some("text-base font-semibold".into()),
        heading5: Some("text-sm font-semibold".into()),
        heading6: Some("text-sm font-medium".into()),
        blockquote: Some(QUOTE.into()),
        code_block: Some(CODE_BLOCK.into()),
        code_block_code: Some("font-mono".into()),
        code: Some(CODE.into()),
        link: Some("underline".into()),
        table_cell: Some(CELL.into()),
        table_header_cell: Some(HEADER.into()),
        rule: Some(RULE.into()),
        ..Default::default()
    }
}

fn part(style: StyleRefinement) -> Option<PartStyle> {
    Some(PartStyle::from(Style::from(style)))
}

/// Resolve the preview's part colors from the current surface palette.
pub fn preview_styles(p: SurfacePalette) -> TextViewStyles {
    let style = StyleRefinement::default;
    TextViewStyles {
        root: part(style().text_color(p.text)),
        list_marker: part(style().text_color(p.muted)),
        blockquote: part(style().border_color(p.border).text_color(p.muted)),
        code_block: part(style().bg(p.inset).border_color(p.hairline)),
        code_block_header: part(style().text_color(p.muted)),
        code_block_code: part(style().text_color(p.text)),
        code: part(style().bg(p.inset).text_color(p.text)),
        link: part(style().text_color(p.primary)),
        table_grid: part(style().border_color(p.border)),
        table_cell: part(style().bg(p.panel).border_color(p.hairline)),
        table_header_cell: part(style().bg(p.inset).border_color(p.border)),
        rule: part(style().bg(p.hairline)),
        ..Default::default()
    }
}

/// Bind both the source and the palette reactively. The host handles link presses.
pub fn markdown_preview(
    markdown: impl Fn() -> SharedString + 'static,
    palette: impl Fn() -> SurfacePalette + Copy + 'static,
) -> TextViewElement {
    nsh_base::text_view()
        .markdown(move || Some(markdown()))
        .selectable(true)
        .classes(preview_classes())
        .styles(move || preview_styles(palette()))
}

/// Heuristic warning for source constructs that block editing can rewrite.
/// Skips fenced code examples. A negative result does not guarantee lossless editing.
pub fn has_lossy_constructs(source: &str) -> bool {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut lines = source.lines();
    if let Some(marker @ ("---" | "+++")) = lines.next().map(str::trim_end)
        && lines.any(|line| line.trim_end() == marker)
    {
        return true;
    }

    let mut fence = None;
    for line in source.lines().map(str::trim_start) {
        if let Some((marker, width)) = fence {
            let trimmed = line.trim_end();
            if trimmed.len() >= width && trimmed.trim_start_matches(marker).is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some(marker @ ('`' | '~')) = line.chars().next() {
            let width = line.len() - line.trim_start_matches(marker).len();
            if width >= 3 {
                fence = Some((marker, width));
                continue;
            }
        }
        if line
            .strip_prefix("[^")
            .and_then(|s| s.split_once("]:"))
            .is_some_and(|(id, _)| !id.is_empty() && !id.contains(']'))
        {
            return true;
        }
        if let Some(html) = line.strip_prefix('<') {
            const BLOCK_TAGS: &[&str] = &[
                "address",
                "article",
                "aside",
                "blockquote",
                "body",
                "caption",
                "center",
                "dd",
                "details",
                "dialog",
                "div",
                "dl",
                "dt",
                "fieldset",
                "figcaption",
                "figure",
                "footer",
                "form",
                "h1",
                "h2",
                "h3",
                "h4",
                "h5",
                "h6",
                "head",
                "header",
                "hr",
                "html",
                "iframe",
                "li",
                "main",
                "nav",
                "ol",
                "p",
                "pre",
                "script",
                "section",
                "style",
                "summary",
                "table",
                "tbody",
                "td",
                "textarea",
                "tfoot",
                "th",
                "thead",
                "tr",
                "ul",
            ];
            let name = html
                .trim_start_matches('/')
                .split(['>', '/', ' ', '\t'])
                .next()
                .unwrap_or_default();
            if html.starts_with("!--")
                || BLOCK_TAGS.iter().any(|tag| tag.eq_ignore_ascii_case(name))
            {
                return true;
            }
        }
    }
    false
}

#[cfg(feature = "rich-editor")]
pub use editor::*;

#[cfg(feature = "rich-editor")]
mod editor {
    use super::*;
    use nsh_base::rich_editor::{
        extensions::{ExtensionManager, kit},
        formats::{DocFormat, MarkdownFormat},
        model::{Node, Schema},
        state::{EditorState, Plugin},
        view::{PartStyles, RichEditorClasses, RichEditorStyles},
    };
    use std::sync::OnceLock;

    /// Reserve a left gutter for block handles. Document bodies use tighter outer padding.
    pub fn rich_classes(document_body: bool) -> RichEditorClasses {
        let map = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|&(k, v)| (k.to_owned(), v.to_owned()))
                .collect()
        };
        let mut c = RichEditorClasses::default();
        c.content = Some(
            if document_body {
                "gap-2 pl-10 pr-2 py-2"
            } else {
                "gap-2 pl-10 pr-3 py-3"
            }
            .into(),
        );
        c.task_checkbox = Some("size-4 mt-1 mr-2 shrink-0 rounded border".into());
        c.task_checkmark = Some("text-xs font-bold".into());
        c.nodes = Some(map(&[
            ("paragraph", PARAGRAPH),
            ("heading[level=1]", H1),
            ("heading[level=2]", H2),
            ("heading[level=3]", H3),
            ("blockquote", QUOTE),
            ("codeBlock", CODE_BLOCK),
            ("bulletList", "gap-1 pl-6"),
            ("orderedList", "gap-1 pl-6"),
            ("taskList", "gap-1"),
            ("horizontalRule", RULE),
            ("table", "border rounded-md"),
            ("tableRow", "border-b"),
            ("tableCell", CELL),
            ("tableHeader", HEADER),
        ]));
        c.marks = Some(map(&[
            ("bold", "font-semibold"),
            ("italic", "italic"),
            ("strike", "line-through"),
            ("code", CODE),
            ("link", "underline"),
        ]));
        c
    }

    /// Rebuild in the editor's styles callback when the palette changes.
    pub fn rich_styles(p: SurfacePalette) -> RichEditorStyles {
        let style = StyleRefinement::default;
        let parts = |pairs: Vec<(&str, StyleRefinement)>| {
            Some(PartStyles(
                pairs
                    .into_iter()
                    .map(|(k, s)| (k.to_owned(), Style::from(s)))
                    .collect(),
            ))
        };
        let mut s = RichEditorStyles::default();
        s.content = part(style().text_color(p.text));
        s.placeholder = part(style().text_color(p.muted));
        s.bullet_marker = part(style().text_color(p.muted));
        s.ordered_marker = part(style().text_color(p.muted));
        s.caret = part(style().bg(p.primary));
        s.selection = part(style().bg(p.primary.opacity(0.28)));
        s.task_checkbox = part(
            style()
                .border_color(p.border)
                .bg(p.panel)
                .checked(|c| c.bg(p.primary).border_color(p.primary)),
        );
        s.task_checkmark = part(style().text_color(p.on_primary));
        s.nodes = parts(vec![
            (
                "blockquote",
                style().border_color(p.border).text_color(p.muted),
            ),
            ("codeBlock", style().bg(p.inset)),
            ("horizontalRule", style().bg(p.hairline)),
            ("table", style().border_color(p.border)),
            ("tableRow", style().border_color(p.hairline)),
            ("tableCell", style().border_color(p.hairline).bg(p.panel)),
            ("tableHeader", style().border_color(p.border).bg(p.inset)),
        ]);
        s.marks = parts(vec![
            ("code", style().bg(p.inset)),
            ("link", style().text_color(p.primary)),
        ]);
        s
    }

    // NSH node types are tied to their schema by identity.
    fn manager() -> &'static ExtensionManager {
        static MANAGER: OnceLock<ExtensionManager> = OnceLock::new();
        MANAGER.get_or_init(|| {
            ExtensionManager::with_core(vec![kit::starter_kit(), kit::table_kit()])
                .expect("valid Markdown starter and table extensions")
        })
    }

    /// Starter nodes and marks plus GFM-compatible tables.
    pub fn markdown_schema() -> Schema {
        manager().schema().clone()
    }

    /// Create fresh editor plugins, including table navigation and repair.
    ///
    /// # Panics
    /// If the schema did not come from [`markdown_schema`].
    pub fn markdown_plugins(schema: &Schema) -> Vec<Plugin> {
        assert!(schema == manager().schema(), "expected markdown_schema()");
        manager().plugins()
    }

    /// Keep original bytes through undo and equivalent changes. After edits use
    /// the first line ending and preserve the presence of a final newline.
    /// Returns `None` if the current document cannot be serialized.
    pub fn preserve_markdown(state: &EditorState, original: &Node, source: &str) -> Option<String> {
        if state.doc() == original {
            return Some(source.to_owned());
        }
        let format = MarkdownFormat::default();
        let serialized = format.serialize(state.doc()).ok()?;
        let body = serialized.trim_end_matches('\n');
        if format
            .serialize(original)
            .is_ok_and(|s| s.trim_end_matches('\n') == body)
            && format.parse(state.schema(), source).as_ref().ok() == Some(original)
        {
            return Some(source.to_owned());
        }
        let crlf = source
            .split_once('\n')
            .is_some_and(|(first, _)| first.ends_with('\r'));
        let mut result = if crlf {
            body.replace('\n', "\r\n")
        } else {
            body.to_owned()
        };
        if source.ends_with('\n') {
            result.push_str(if crlf { "\r\n" } else { "\n" });
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_about_frontmatter_html_and_footnotes() {
        for source in [
            "---\r\ntitle: Test\r\n---\r\n# Test",
            "+++\ntitle = 'Test'\n+++",
            "intro\n\n<div class='note'>note</div>",
            "<DETAILS>more</DETAILS>",
            "<script>run()</script>",
            "<style>p {}</style>",
            "<!-- comment -->",
            "reference[^1]\n\n[^1]: note",
        ] {
            assert!(has_lossy_constructs(source), "{source:?}");
        }
        for source in [
            "# Title\n\n**bold** and [link](https://example.org)",
            "---\nJust a rule",
            "<dividend@example.org>",
            "text [^reference]",
            "```html\n<div>sample</div>\n```",
            "~~~\n[^1]: example\n~~~",
        ] {
            assert!(!has_lossy_constructs(source), "{source:?}");
        }
    }

    #[cfg(feature = "rich-editor")]
    mod editing {
        use super::*;
        use nsh_base::rich_editor::{
            extensions::undo,
            formats::{DocFormat, MarkdownFormat},
            state::{EditorState, EditorStateConfig},
        };

        fn open(source: &str) -> EditorState {
            let schema = markdown_schema();
            let plugins = markdown_plugins(&schema);
            let doc = MarkdownFormat::default().parse(&schema, source).unwrap();
            EditorState::create(EditorStateConfig::new(schema).doc(doc).plugins(plugins)).unwrap()
        }

        fn edit(state: &EditorState) -> EditorState {
            let mut tr = state.tr();
            tr.insert_text("New ", Some(1), Some(1));
            state.apply(tr).unwrap()
        }

        #[test]
        fn unchanged_and_undone_documents_keep_source_bytes() {
            for source in ["Title\r\n=====\r\n\r\n_body_\r\n", "Title\n=====\n\n_body_"] {
                let state = open(source);
                let original = state.doc();
                assert_eq!(
                    preserve_markdown(&state, original, source).as_deref(),
                    Some(source)
                );
                let changed = edit(&state);
                assert_ne!(changed.doc(), original);
                let mut transaction = None;
                assert!(undo(&changed, Some(&mut |tr| transaction = Some(tr))));
                let restored = changed.apply(transaction.unwrap()).unwrap();
                assert_eq!(
                    preserve_markdown(&restored, original, source).as_deref(),
                    Some(source)
                );
            }
        }

        #[test]
        fn real_edits_keep_line_endings_and_final_newline_convention() {
            for newline in ["\r\n", "\n"] {
                for end in ["", newline] {
                    let source = format!("Title{newline}====={newline}{newline}body{end}");
                    let state = open(&source);
                    let expected = format!("# New Title{newline}{newline}body{end}");
                    assert_eq!(
                        preserve_markdown(&edit(&state), state.doc(), &source),
                        Some(expected)
                    );
                }
            }
        }

        #[test]
        fn gfm_pipe_table_round_trips_with_header_and_body_cells() {
            let state = open("| a | b |\n|---|---|\n| 1 | 2 |");
            let table = state.doc().child(0);
            assert_eq!(table.ty().name(), "table");
            assert_eq!(table.child_count(), 2);
            for (i, cells) in [["a", "b"], ["1", "2"]].iter().enumerate() {
                let row = table.child(i);
                assert_eq!(row.child_count(), 2);
                for (j, value) in cells.iter().enumerate() {
                    let cell = row.child(j);
                    assert_eq!(
                        cell.ty().name(),
                        if i == 0 { "tableHeader" } else { "tableCell" }
                    );
                    assert_eq!(cell.text_content(), *value);
                }
            }
            let format = MarkdownFormat::default();
            let output = format.serialize(state.doc()).unwrap();
            assert!(output.starts_with('|'), "{output}");
            assert_eq!(&format.parse(state.schema(), &output).unwrap(), state.doc());
        }
    }
}
