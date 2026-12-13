//! Rich Markdown for rule text. The caller owns the stored Markdown.
mod blocks;
mod format;

use super::prelude::*;
use blocks::{SLASH, block_handle, blocks, slash_menu};
use format::format_bar;
use nsh_base::rich_editor::{
    extensions::{starter, suggestion::exit_suggestion},
    formats::{DocFormat, MarkdownFormat},
    model::Node,
    state::{EditorState, EditorStateConfig, TextSelection},
    view::{
        EditorSession, NodeViews, PartStyles, RichEditorClasses, RichEditorStyles, rich_editor,
    },
};
use nsh_base::text_view::PartStyle;
use nsh_core::element::{Style, StyleRefinement};
use precept_ui_core::i18n::Msg;
use std::{
    collections::BTreeMap,
    future::poll_fn,
    rc::Rc,
    sync::{Arc, Mutex},
    task::{Poll, Waker},
};

const EDITOR_MIN: f32 = 166.0;
const EDITOR_MAX: f32 = 360.0;

fn session(markdown: &str) -> EditorSession {
    let schema = starter::schema();
    let mut plugins = starter::plugins(&schema);
    plugins.insert(0, blocks::slash_plugin());
    let format = MarkdownFormat::default();
    let doc = format
        .parse(&schema, markdown)
        .or_else(|_| format.parse(&schema, ""))
        .expect("starter accepts an empty Markdown document");
    let state = EditorState::create(EditorStateConfig::new(schema).doc(doc).plugins(plugins))
        .expect("valid starter editor state");
    EditorSession::new(state, NodeViews::new())
}

/// Preserve the original spelling, whitespace and line endings while the
/// document is structurally or Markdown-equivalently unchanged, including undo.
fn markdown(state: &EditorState, original: &Node, source: &str) -> Option<String> {
    let format = MarkdownFormat::default();
    if state.doc() == original {
        return Some(source.to_owned());
    }
    let value = format
        .serialize(state.doc())
        .ok()
        .map(|value| value.trim_end_matches('\n').to_owned())?;
    let original_value = format
        .parse(state.schema(), source)
        .ok()
        .filter(|doc| doc == original)
        .and_then(|_| format.serialize(original).ok())
        .map(|value| value.trim_end_matches('\n').to_owned());
    Some(if original_value.as_deref() == Some(value.as_str()) {
        source.to_owned()
    } else {
        value
    })
}

/// Typography and spacing of the document's parts (no colors: those come
/// from the palette in [`styles`]). Sizes are steps of the type scale.
fn classes(document_body: bool) -> RichEditorClasses {
    let map = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    let mut c = RichEditorClasses::default();
    c.content = Some(if document_body {
        "gap-2 pl-10 pr-2 py-2".into()
    } else {
        "gap-2 pl-10 pr-3 py-3".into()
    });
    c.nodes = Some(map(&[
        ("paragraph", "leading-relaxed"),
        ("heading[level=1]", "text-xl font-semibold"),
        ("heading[level=2]", "text-base font-semibold"),
        ("heading[level=3]", "text-sm font-semibold"),
        ("blockquote", "border-l-2 pl-3 italic"),
        ("codeBlock", "font-mono text-xs rounded-md px-3 py-2"),
        ("bulletList", "gap-1 pl-6"),
        ("orderedList", "gap-1 pl-6"),
        ("taskList", "gap-1"),
        ("horizontalRule", "h-px my-2"),
    ]));
    c.marks = Some(map(&[
        ("bold", "font-semibold"),
        ("italic", "italic"),
        ("strike", "line-through"),
        ("code", "font-mono text-xs rounded px-1"),
        ("link", "underline"),
    ]));
    c
}

/// The document's colors, from the palette (rebuilt when the theme changes).
fn styles(model: Signal<Model>) -> RichEditorStyles {
    let p = palette(model);
    let part = |s: StyleRefinement| Some(PartStyle::from(Style::from(s)));
    let parts = |pairs: Vec<(&str, StyleRefinement)>| {
        Some(PartStyles(
            pairs
                .into_iter()
                .map(|(k, s)| (k.to_owned(), Style::from(s)))
                .collect(),
        ))
    };
    let mut s = RichEditorStyles::default();
    s.placeholder = part(StyleRefinement::default().text_color(p.muted));
    s.bullet_marker = part(StyleRefinement::default().text_color(p.muted));
    s.ordered_marker = part(StyleRefinement::default().text_color(p.muted));
    s.caret = part(StyleRefinement::default().bg(p.primary));
    s.selection = part(StyleRefinement::default().bg(p.primary.opacity(0.28)));
    s.nodes = parts(vec![
        (
            "blockquote",
            StyleRefinement::default()
                .border_color(p.border)
                .text_color(p.muted),
        ),
        ("codeBlock", StyleRefinement::default().bg(p.inset)),
        ("horizontalRule", StyleRefinement::default().bg(p.hairline)),
    ]);
    s.marks = parts(vec![
        ("code", StyleRefinement::default().bg(p.inset)),
        ("link", StyleRefinement::default().text_color(p.primary)),
    ]);
    s
}

/// Read-only Markdown (a rule's text): rendered with the theme's text color,
/// selectable for copying.
pub fn markdown_view(model: Signal<Model>, markdown: String) -> impl IntoElement {
    view()
        .text_color(move || palette(model).text)
        .text_size(scale::text::sized(scale::text::BODY))
        .child(nsh_base::text_view().markdown(markdown).selectable(true))
}

fn popup_entrance() -> Motion {
    let (x1, y1, x2, y2) = motion::SETTLE;
    motion().entering(
        MotionSpec::new(KeyframeTiming::new(motion::FAST).easing(Easing::Bezier(x1, y1, x2, y2)))
            .values(MotionChannel::Scale, [motion::ENTER, 1.0])
            .values(MotionChannel::Opacity, [0.0, 1.0]),
    )
}

/// Observe plugin-only transactions as well as document/selection changes.
fn session_revision(editor: &EditorSession) -> Signal<u64> {
    let state: Arc<Mutex<(bool, Option<Waker>)>> = Arc::default();
    let changed = state.clone();
    let id = editor.subscribe(Arc::new(move |_| {
        let wake = {
            let mut flag = changed.lock().expect("editor notification lock");
            flag.0 = true;
            flag.1.take()
        };
        if let Some(wake) = wake {
            wake.wake();
        }
    }));
    let session = editor.clone();
    cleanup(move || session.unsubscribe(id));
    let revision = signal(0_u64);
    spawn(async move {
        loop {
            poll_fn(|cx| {
                let mut flag = state.lock().expect("editor notification lock");
                if std::mem::take(&mut flag.0) {
                    Poll::Ready(())
                } else {
                    flag.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            })
            .await;
            revision.update(|r| *r += 1);
        }
    });
    revision
}

pub(super) type EscapeHandler = Signal<Option<Rc<dyn Fn() -> bool>>>;

/// Labelled rule editor. The initial source belongs to this mounted draft.
#[allow(clippy::too_many_arguments)]
pub(super) fn edit_markdown(
    model: Signal<Model>,
    id: &'static str,
    label: impl Fn() -> SharedString + 'static,
    source: String,
    editable: impl Fn() -> bool + Clone + 'static,
    on_change: impl Fn(String) + 'static,
    controls: Option<(EscapeHandler, ElementRef)>,
    document_body: bool,
) -> AnyElement {
    let editor = session(&source);
    let original = editor.state().doc().clone();
    let revision = session_revision(&editor);
    let focused = signal(false);
    let menu_open = signal(None::<usize>);
    let format_ref = element_ref();
    let current_block = {
        let editor = editor.clone();
        computed(move || {
            revision.get();
            let state = editor.state();
            let head = state.selection().head();
            blocks(state.doc())
                .position(|(start, node)| head < start + node.node_size())
                .unwrap_or_default()
        })
    };
    let layout = signal(0_u64);
    let link = signal(false);
    let look = computed(move || {
        let m = model.get();
        (m.theme, m.color_mode, m.high_contrast, m.dark)
    });
    let has_selection = {
        let editor = editor.clone();
        let editable = editable.clone();
        computed(move || {
            revision.get();
            let state = editor.state();
            let selection = state.selection();
            editable() && selection.as_node().is_none() && !selection.empty()
        })
    };
    effect(move || {
        if !focused.get() {
            return;
        }
        let options = KeyOptions {
            when: nsh_core::keymap::When::Always,
            over_focused: nsh_core::keymap::OverFocused::Always,
            ..Default::default()
        };
        // The editor's hidden input is outside the selection bar's focus order.
        if has_selection.get() {
            on_key_with("Tab", options, move |_| format_ref.focus());
        } else {
            on_key_with(
                "Tab",
                KeyOptions {
                    pass_through: true,
                    ..options
                },
                |_| {},
            );
        }
        on_key_with(
            "Shift+Tab",
            KeyOptions {
                pass_through: true,
                ..options
            },
            |_| {},
        );
        crate::shortcuts::bind(model, "rule.document.block-menu", options, move || {
            menu_open.set(Some(current_block.get_untracked()));
        });
    });
    let bubble = {
        let editor = editor.clone();
        when(has_selection, move || {
            format_bar(model, editor.clone(), revision, link, format_ref)
        })
    };
    if let Some((handler, _)) = controls {
        let editor = editor.clone();
        handler.set(Some(Rc::new(move || {
            if menu_open.get_untracked().is_some() {
                menu_open.set(None);
                editor.focus();
                return true;
            }
            if editor.run(&exit_suggestion(SLASH)) {
                return true;
            }
            if link.get_untracked() {
                link.set(false);
                editor.focus();
                return true;
            }
            let state = editor.state();
            if !state.selection().empty() {
                let mut tr = state.tr();
                tr.set_selection(TextSelection::create(
                    state.doc(),
                    state.selection().head(),
                    None,
                ));
                let _ = editor.dispatch(tr);
                editor.focus();
                return true;
            }
            false
        })));
        // The dialog that owns the handler may be disposed first.
        cleanup(move || {
            handler.try_set(None);
        });
    }
    let handles = {
        let editor = editor.clone();
        let draw = editor.clone();
        let editable = editable.clone();
        let rows = computed(move || {
            revision.get();
            layout.get();
            if !editable() {
                return Vec::new();
            }
            let state = editor.state();
            blocks(state.doc())
                .filter_map(|(pos, node)| {
                    editor
                        .node_rect(pos)
                        .map(|bounds| (pos, node.ty().name().to_owned(), bounds.origin.y))
                })
                .collect::<Vec<_>>()
        });
        dynamic(move || {
            let state = draw.state();
            view()
                .absolute()
                .inset(px(0.0))
                .pointer_events(PointerEvents::BoxNone)
                .children(rows.get().into_iter().filter_map(|(pos, kind, top)| {
                    let index = blocks(state.doc()).position(|(start, _)| start == pos)?;
                    Some(
                        view()
                            .absolute()
                            .left(px(scale::radius::SMALL))
                            .top(top)
                            .child(block_handle(
                                model,
                                &draw,
                                index,
                                state.doc().child_count(),
                                &kind,
                                menu_open,
                            )),
                    )
                }))
        })
    };
    let layer = view()
        .absolute()
        .inset(px(0.0))
        .pointer_events(PointerEvents::BoxNone)
        .child(handles)
        .child(slash_menu(
            model,
            editor.clone(),
            revision,
            layout,
            editable.clone(),
        ));
    let changed = editor.clone();
    let mut editor_view = rich_editor()
        .editor(editor)
        .test_id(id)
        .accessibility_label(move || Some(label()))
        .placeholder(move || Some(model.with(|m| m.word(Msg::RuleDocumentBodyHint)).into()))
        .editable(editable)
        .on_focus(move || focused.set(true))
        .on_blur(move || focused.set(false))
        .classes(classes(document_body))
        .styles(move || {
            look.get();
            untracked(|| styles(model))
        })
        .w_full()
        .text_size(scale::text::sized(scale::text::BODY))
        .text_color(move || palette(model).text)
        .bubble_menu(bubble)
        .content_layer(layer)
        .on_content_size_change(move |_: &nsh_base::rich_editor::view::RichEditorEvent| {
            layout.update(|value| *value += 1)
        })
        .on_selection_change(move |_: &_| link.set(false))
        .on_change(move |_: &_| {
            if let Some(value) = markdown(&changed.state(), &original, &source) {
                on_change(value);
            }
        });
    if document_body {
        editor_view = editor_view.flex_1().min_h_0();
    } else {
        editor_view =
            editor_view.h(move || px((window().height.0 * 0.30).clamp(EDITOR_MIN, EDITOR_MAX)));
    }
    if let Some((_, reference)) = controls {
        editor_view = editor_view.element_ref(&reference);
    }
    if document_body {
        view()
            .w_full()
            .flex_1()
            .min_h(px(scale::layout::DOCUMENT_BODY_MIN))
            .overflow_hidden()
            .rounded(px(scale::radius::CONTROL))
            .focus_within(move |s| {
                s.ring(px(2.0))
                    .ring_color(palette(model).primary.opacity(0.25))
            })
            .child(editor_view)
            .into_element()
    } else {
        view()
            .w_full()
            .rounded(px(scale::radius::CONTROL))
            .border_1()
            .border_color(move || palette(model).border)
            .bg(move || palette(model).panel)
            .focus_within(move |s| {
                s.border_color(palette(model).primary)
                    .ring(px(3.0))
                    .ring_color(palette(model).primary.opacity(0.25))
            })
            .child(editor_view)
            .into_element()
    }
}

/// A Markdown editor with the same block and selection controls as a rule.
pub fn markdown_input(
    model: Signal<Model>,
    id: &'static str,
    label: impl Fn() -> SharedString + 'static,
    initial: impl Fn() -> String + 'static,
    on_change: impl Fn(String) + 'static,
) -> impl IntoElement {
    edit_markdown(
        model,
        id,
        label,
        untracked(initial),
        || true,
        on_change,
        None,
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};

    const BODY: &str = "id:rule-document.body";

    #[component]
    fn MarkdownFixture() -> impl IntoElement {
        let model = signal(Model::fixture());
        let value = signal(String::new());
        view()
            .gap_2()
            .child(edit_markdown(
                model,
                "rule-document.body",
                || "Rule text".into(),
                String::new(),
                || true,
                move |edited| value.set(edited),
                None,
                false,
            ))
            .child(text(move || format!("Stored: {:?}", value.get())))
    }

    fn app() -> nsh_testing::Headless {
        let mut cfg = EngineConfig::new(Root::of::<MarkdownFixture>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for(BODY).unwrap();
        app
    }

    #[test]
    fn round_trip_preserves_original_markdown_byte_for_byte() {
        for source in [
            "",
            "# Title\r\n\r\n* Square  \r\n* Circle\r\n",
            "1. First\n2. Second\n\n> Quoted\n\n```rs\nlet x = 1;\n```\n",
            "- [ ] Open\n- [x] Done\n\n***\n\n[Link](/local) and __bold__  \n下一行",
            "\nLeading and trailing blank lines\n\n\n",
        ] {
            let editor = session(source);
            let initial = editor.state().doc().clone();
            assert_eq!(
                markdown(&editor.state(), &initial, source).as_deref(),
                Some(source)
            );
        }
    }

    #[test]
    fn undo_restores_the_original_markdown_byte_for_byte() {
        use nsh_base::rich_editor::extensions::history;

        let source = "# Title\r\n\r\n* Square  \r\n* Circle\r\n";
        let editor = session(source);
        let original = editor.state().doc().clone();
        let mut tr = editor.state().tr();
        tr.insert_text("X", Some(1), None);
        let changed = editor.state().apply(tr).unwrap();
        assert_ne!(changed.doc(), &original);
        assert_ne!(
            markdown(&changed, &original, source).as_deref(),
            Some(source)
        );

        let mut transaction = None;
        assert!(history::undo(
            &changed,
            Some(&mut |tr| transaction = Some(tr))
        ));
        let undone = changed.apply(transaction.unwrap()).unwrap();
        assert_eq!(
            markdown(&undone, &original, source).as_deref(),
            Some(source)
        );
    }

    #[test]
    fn slash_menu_inserts_each_block_using_the_keyboard() {
        for (index, suffix) in [
            "# Example",
            "- Example",
            "1. Example",
            "- [ ] Example",
            "> Example",
            "```\nExample\n```",
            "---\n\nExample",
        ]
        .into_iter()
        .enumerate()
        {
            let mut app = app();
            app.type_text(BODY, "/").unwrap();
            app.wait_for("id:rule-document.slash").unwrap();
            for _ in 0..index {
                app.press_key("down").unwrap();
            }
            app.press_key("enter").unwrap();
            app.type_text(BODY, "Example").unwrap();
            app.wait_for(&format!("Stored: {suffix:?}")).unwrap();
        }
    }

    #[test]
    fn markdown_input_rules_convert_the_prefixes() {
        for (prefix, expected) in [
            ("# ", "# Example"),
            ("- ", "- Example"),
            ("1. ", "1. Example"),
            ("> ", "> Example"),
            ("``` ", "```\nExample\n```"),
        ] {
            let mut app = app();
            app.type_text(BODY, prefix).unwrap();
            app.type_text(BODY, "Example").unwrap();
            app.wait_for(&format!("Stored: {expected:?}")).unwrap();
        }
    }

    #[test]
    fn every_selection_format_action_is_keyboard_reachable() {
        for (tabs, expected) in [(0, "**First**"), (1, "*First*"), (2, "`First`")] {
            let mut app = app();
            app.type_text(BODY, "First").unwrap();
            app.press_key("shift+home").unwrap();
            app.wait_for("id:rule-document.format").unwrap();
            app.press_key("tab").unwrap();
            for _ in 0..tabs {
                app.press_key("right").unwrap();
            }
            app.press_key("enter").unwrap();
            app.wait_for(&format!("Stored: {expected:?}")).unwrap();
        }
    }

    #[test]
    fn selection_shows_format_bar_and_block_actions_edit_markdown() {
        let mut app = app();
        app.type_text(BODY, "First").unwrap();
        assert!(app.screen().count("id:rule-document.format").unwrap() == 0);
        app.press_key("shift+home").unwrap();
        app.wait_for("id:rule-document.format").unwrap();
        app.press_key("tab").unwrap();
        app.press_key("enter").unwrap();
        app.wait_for("Stored: \"**First**\"").unwrap();

        app.press_key("right").unwrap();
        app.press_key("enter").unwrap();
        app.type_text(BODY, "Second").unwrap();
        app.wait_for("id:rule-document.block.actions").unwrap();
        app.press("id:rule-document.block.actions >> nth=0")
            .unwrap();
        app.press("id:rule-document.block.move-down").unwrap();
        app.wait_for("Stored: \"**Second**\\n\\n**First**\"")
            .unwrap();
        app.press("id:rule-document.block.actions >> nth=0")
            .unwrap();
        app.press("id:rule-document.block.delete").unwrap();
        app.wait_for("Stored: \"**First**\"").unwrap();
    }
    #[test]
    fn block_conversion_and_both_move_directions_work_from_the_keyboard() {
        let mut app = app();
        app.type_text(BODY, "First").unwrap();
        app.press_key("right").unwrap();
        app.press_key("enter").unwrap();
        app.type_text(BODY, "Second").unwrap();

        app.press_key("shift+f10").unwrap();
        app.wait_for("id:rule-document.block.turn-into.heading")
            .unwrap();
        app.wait(std::time::Duration::from_millis(300)).unwrap();
        app.press_key("home").unwrap();
        app.press_key("enter").unwrap();
        app.wait_for("Stored: \"First\\n\\n# Second\"").unwrap();

        app.press_key("shift+f10").unwrap();
        app.wait_for("id:rule-document.block.move-up").unwrap();
        app.wait(std::time::Duration::from_millis(300)).unwrap();
        app.press_key("home").unwrap();
        for _ in 0..7 {
            app.press_key("down").unwrap();
        }
        app.press_key("enter").unwrap();
        app.wait_for("Stored: \"# Second\\n\\nFirst\"").unwrap();

        app.press_key("shift+f10").unwrap();
        app.wait_for("id:rule-document.block.move-down").unwrap();
        app.wait(std::time::Duration::from_millis(300)).unwrap();
        app.press_key("home").unwrap();
        for _ in 0..7 {
            app.press_key("down").unwrap();
        }
        app.press_key("enter").unwrap();
        app.wait_for("Stored: \"First\\n\\n# Second\"").unwrap();
    }

    #[test]
    fn block_menu_opens_from_the_keyboard_and_deletes_the_current_block() {
        let mut app = app();
        app.type_text(BODY, "An editable block").unwrap();
        app.wait_for("id:rule-document.block.actions").unwrap();
        app.press_key("shift+f10").unwrap();
        app.wait_for("Delete block").unwrap();
        app.press_key("end").unwrap();
        app.press_key("enter").unwrap();
        app.wait_for("Stored: \"\"").unwrap();
    }

    #[test]
    fn selected_text_can_be_linked() {
        let mut app = app();
        app.type_text(BODY, "Reference").unwrap();
        app.press_key("shift+home").unwrap();
        app.wait_for("id:rule-document.format").unwrap();
        app.press_key("tab").unwrap();
        for _ in 0..3 {
            app.press_key("right").unwrap();
        }
        app.press_key("enter").unwrap();
        app.wait_for("id:rule-document.format.address").unwrap();
        app.type_text("id:rule-document.format.address", "https://example.test/")
            .unwrap();
        app.press_key("enter").unwrap();
        app.wait_for("Stored: \"[Reference](https://example.test/)\"")
            .unwrap();
    }
}
