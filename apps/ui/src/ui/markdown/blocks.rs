//! Block insertion, transformation and anchor menus.
use super::popup_entrance;
use crate::ui::prelude::*;
use crate::ui::{ButtonSize, ButtonVariant, icons};
use nsh_base::rich_editor::{
    extensions::suggestion::{
        SuggestionOptions, set_suggestion_open, suggestion, suggestion_state,
    },
    model::{Fragment, Node, Schema},
    state::{Plugin, Selection},
    view::EditorSession,
};
use precept_ui_core::i18n::Msg;
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

pub(super) const SLASH: &str = "rule-blocks";

pub(super) fn slash_plugin() -> Plugin {
    let mut slash = SuggestionOptions::default();
    slash.key = SLASH.into();
    slash.trigger.char = "/".into();
    slash.trigger.start_of_line = true;
    slash.capture_keys = ["ArrowUp", "ArrowDown", "Enter"].map(str::to_owned).into();
    slash.allow = Some(Arc::new(|state, range, _| {
        state
            .doc()
            .resolve(range.from)
            .is_ok_and(|pos| pos.depth == 1 && pos.parent().ty().name() == "paragraph")
    }));
    suggestion(slash)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    Paragraph,
    Heading,
    Bullet,
    Number,
    Checklist,
    Quote,
    Code,
    Divider,
}

impl Block {
    const INSERT: [Self; 7] = [
        Self::Heading,
        Self::Bullet,
        Self::Number,
        Self::Checklist,
        Self::Quote,
        Self::Code,
        Self::Divider,
    ];

    fn label(self) -> Msg {
        match self {
            Self::Paragraph => Msg::RuleBlockParagraph,
            Self::Heading => Msg::RuleBlockHeading,
            Self::Bullet => Msg::RuleBlockBullet,
            Self::Number => Msg::RuleBlockNumber,
            Self::Checklist => Msg::RuleBlockChecklist,
            Self::Quote => Msg::RuleBlockQuote,
            Self::Code => Msg::RuleBlockCode,
            Self::Divider => Msg::RuleBlockDivider,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Paragraph => "paragraph",
            Self::Heading => "heading",
            Self::Bullet => "bulletList",
            Self::Number => "orderedList",
            Self::Checklist => "taskList",
            Self::Quote => "blockquote",
            Self::Code => "codeBlock",
            Self::Divider => "horizontalRule",
        }
    }

    fn test_id(self) -> &'static str {
        match self {
            Self::Paragraph => "rule-document.block.paragraph",
            Self::Heading => "rule-document.block.heading",
            Self::Bullet => "rule-document.block.bulleted-list",
            Self::Number => "rule-document.block.numbered-list",
            Self::Checklist => "rule-document.block.checklist",
            Self::Quote => "rule-document.block.quote",
            Self::Code => "rule-document.block.code",
            Self::Divider => "rule-document.block.divider",
        }
    }

    fn action_test_id(self) -> &'static str {
        match self {
            Self::Paragraph => "rule-document.block.turn-into.paragraph",
            Self::Heading => "rule-document.block.turn-into.heading",
            Self::Bullet => "rule-document.block.turn-into.bulleted-list",
            Self::Number => "rule-document.block.turn-into.numbered-list",
            Self::Checklist => "rule-document.block.turn-into.checklist",
            Self::Quote => "rule-document.block.turn-into.quote",
            Self::Code => "rule-document.block.turn-into.code",
            Self::Divider => "rule-document.block.turn-into.divider",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Paragraph => icons::FILE,
            Self::Heading => icons::HEADING,
            Self::Bullet => icons::LIST,
            Self::Number => icons::LIST_ORDERED,
            Self::Checklist => icons::CHECK,
            Self::Quote => icons::QUOTE,
            Self::Code => icons::CODE_BLOCK,
            Self::Divider => icons::DIVIDER,
        }
    }

    fn node(self, schema: &Schema, inline: Fragment) -> Option<Node> {
        let node = |kind, attrs, content| {
            schema
                .node_type(kind)?
                .create_checked(attrs, content, Vec::new())
                .ok()
        };
        match self {
            Self::Paragraph => node("paragraph", None, inline),
            Self::Heading => node(
                "heading",
                Some(BTreeMap::from([("level".into(), json!(1))])),
                inline,
            ),
            Self::Quote => node("blockquote", None, node("paragraph", None, inline)?.into()),
            Self::Bullet | Self::Number | Self::Checklist => {
                let item = if self == Self::Checklist {
                    "taskItem"
                } else {
                    "listItem"
                };
                node(
                    self.kind(),
                    None,
                    node(item, None, node("paragraph", None, inline)?.into())?.into(),
                )
            }
            Self::Code => {
                let plain = inline
                    .children()
                    .iter()
                    .map(Node::text_content)
                    .collect::<String>();
                let text = (!plain.is_empty()).then(|| schema.text(&plain, Vec::new()));
                node("codeBlock", None, text.into())
            }
            Self::Divider => node("horizontalRule", None, Fragment::empty()),
        }
    }
}

/// Commit a top-level replacement and keep one undo step for the whole edit.
fn replace(
    editor: &EditorSession,
    from: usize,
    to: usize,
    blocks: Vec<Node>,
    cursor: usize,
) -> bool {
    let state = editor.state();
    let mut tr = state.tr();
    if tr.replace_with(from, to, Fragment::from(blocks)).is_err() || !tr.doc_changed() {
        return false;
    }
    if let Ok(pos) = tr.doc().resolve(cursor.min(tr.doc().content().size())) {
        tr.set_selection(Selection::near(&pos, 1));
    }
    tr.scroll_into_view();
    editor.dispatch(tr).is_ok()
}

fn insert_block(editor: &EditorSession, block: Block) {
    let state = editor.state();
    let Some(slash) = suggestion_state(&state, SLASH).filter(|slash| slash.active) else {
        return;
    };
    let doc = state.doc();
    let Some((start, current)) = blocks(doc)
        .find(|(pos, node)| *pos < slash.range.from && slash.range.to < *pos + node.node_size())
    else {
        return;
    };
    let Some(inserted) = block.node(state.schema(), Fragment::empty()) else {
        return;
    };
    let next = start + inserted.node_size();
    let rest = current
        .content()
        .cut(slash.range.to - start - 1, current.content().size());
    let mut replacement = vec![inserted];
    if !rest.children().is_empty() || block == Block::Divider {
        replacement.extend(Block::Paragraph.node(state.schema(), rest));
    }
    let cursor = if block == Block::Divider {
        next + 1
    } else {
        start + 1
    };
    replace(
        editor,
        start,
        start + current.node_size(),
        replacement,
        cursor,
    );
    editor.focus();
}

pub(super) fn blocks(doc: &Node) -> impl Iterator<Item = (usize, &Node)> {
    doc.content().children().iter().scan(0, |position, node| {
        let start = *position;
        *position += node.node_size();
        Some((start, node))
    })
}

fn move_block(editor: &EditorSession, index: usize, up: bool) {
    let state = editor.state();
    let first = if up {
        let Some(previous) = index.checked_sub(1) else {
            return;
        };
        previous
    } else {
        index
    };
    let mut adjacent = blocks(state.doc()).skip(first);
    let (Some((start, before)), Some((second, after))) = (adjacent.next(), adjacent.next()) else {
        return;
    };
    if !reduce_motion() {
        use nsh_core::{LayoutAnimation, LayoutCurve, LayoutTransition};
        let (x1, y1, x2, y2) = motion::SETTLE;
        animate_layout(LayoutAnimation {
            update: Some(LayoutTransition::new(
                LayoutCurve::bezier(x1, y1, x2, y2),
                motion::FAST,
            )),
            ..Default::default()
        });
    }
    let cursor = if up { start } else { start + after.node_size() };
    replace(
        editor,
        start,
        second + after.node_size(),
        vec![after.clone(), before.clone()],
        cursor + 1,
    );
    editor.focus();
}

fn turn_block(editor: &EditorSession, index: usize, kind: Block) {
    let state = editor.state();
    let Some((start, node)) = blocks(state.doc()).nth(index) else {
        return;
    };
    let mut replacement = Vec::new();
    if node.is_textblock() {
        if kind == Block::Divider && node.content().size() != 0 {
            // A divider has no content lane. Keep the original text after it.
            replacement.extend(kind.node(state.schema(), Fragment::empty()));
            replacement.push(node.clone());
        } else {
            replacement.extend(kind.node(state.schema(), node.content().clone()));
        }
    } else if node.ty().name() == "horizontalRule" {
        replacement.extend(kind.node(state.schema(), Fragment::empty()));
    } else {
        // Convert the text blocks and keep nested/opaque blocks intact.
        for child in node.content().children() {
            let children = if matches!(child.ty().name(), "listItem" | "taskItem") {
                child.content().children()
            } else {
                std::slice::from_ref(child)
            };
            for child in children {
                if child.is_textblock() && kind != Block::Divider {
                    replacement.extend(kind.node(state.schema(), child.content().clone()));
                } else {
                    replacement.push(child.clone());
                }
            }
        }
        if kind == Block::Divider {
            replacement.splice(0..0, kind.node(state.schema(), Fragment::empty()));
        }
    }
    if !replacement.is_empty() {
        replace(
            editor,
            start,
            start + node.node_size(),
            replacement,
            start + 1,
        );
    }
    editor.focus();
}

fn delete_block(editor: &EditorSession, index: usize) {
    let state = editor.state();
    let Some((start, node)) = blocks(state.doc()).nth(index) else {
        return;
    };
    let filler = (state.doc().child_count() == 1)
        .then(|| Block::Paragraph.node(state.schema(), Fragment::empty()))
        .flatten();
    replace(
        editor,
        start,
        start + node.node_size(),
        filler.into_iter().collect(),
        start,
    );
    editor.focus();
}

pub(super) fn block_handle(
    model: Signal<Model>,
    editor: &EditorSession,
    index: usize,
    count: usize,
    kind: &str,
    menu_open: Signal<Option<usize>>,
) -> AnyElement {
    let m = model.get();
    let mut menu = crate::ui::menu(model, move || {
        model.with(|m| m.word(Msg::RuleBlockActions)).into()
    })
    .test_id("rule-document.block.actions")
    .quiet()
    .icon_trigger(icons::GRIP)
    .open_state(
        move || menu_open.get() == Some(index),
        move |open| {
            if open {
                menu_open.set(Some(index));
            } else if menu_open.get_untracked() == Some(index) {
                menu_open.set(None);
            }
        },
    );
    for block in std::iter::once(Block::Paragraph).chain(Block::INSERT) {
        let editor = editor.clone();
        menu = menu.action(
            block.action_test_id(),
            m.word(Msg::RuleBlockTurnInto)
                .replace("{block}", m.word(block.label())),
            block.kind() == kind,
            move || turn_block(&editor, index, block),
        );
    }
    for (id, label, up, end) in [
        (
            "rule-document.block.move-up",
            Msg::RuleBlockUp,
            true,
            index == 0,
        ),
        (
            "rule-document.block.move-down",
            Msg::RuleBlockDown,
            false,
            index + 1 == count,
        ),
    ] {
        let editor = editor.clone();
        menu = menu.action(id, m.word(label), end, move || {
            move_block(&editor, index, up)
        });
    }
    let editor = editor.clone();
    menu.action(
        "rule-document.block.delete",
        m.word(Msg::RuleBlockDelete),
        false,
        move || delete_block(&editor, index),
    )
    .into_element()
}

fn matching_blocks(model: Signal<Model>, query: &str) -> Vec<Block> {
    let m = model.get();
    let query = query.to_lowercase();
    Block::INSERT
        .into_iter()
        .filter(|block| m.word(block.label()).to_lowercase().contains(&query))
        .collect()
}

pub(super) fn slash_menu(
    model: Signal<Model>,
    editor: EditorSession,
    revision: Signal<u64>,
    layout: Signal<u64>,
    editable: impl Fn() -> bool + 'static,
) -> AnyElement {
    let active = signal(None::<String>);
    let picked = signal(0_usize);
    let last_key = signal(0_u64);
    let choices = computed(move || {
        active
            .get()
            .map(|query| matching_blocks(model, &query))
            .unwrap_or_default()
    });
    effect(move || {
        if let Some(block) = choices.get().get(picked.get()) {
            announce_for_accessibility(model.get().word(block.label()));
        }
    });
    let watch = editor.clone();
    effect(move || {
        revision.get();
        let current = watch.state();
        let slash = suggestion_state(&current, SLASH);
        let Some(slash) = slash.filter(|slash| slash.active && editable()) else {
            active.set(None);
            return;
        };
        let query = slash.query.clone().unwrap_or_default();
        if active.get_untracked().as_ref() != Some(&query) {
            active.set(Some(query.clone()));
            picked.set(0);
        }
        let blocks = untracked(|| matching_blocks(model, &query));
        watch.run(&set_suggestion_open(SLASH, !blocks.is_empty()));
        let previous = last_key.get_untracked();
        last_key.set(slash.key_count);
        if previous == slash.key_count || blocks.is_empty() {
            return;
        }
        let index = picked.get_untracked().min(blocks.len() - 1);
        match slash.last_key.as_deref() {
            Some("ArrowUp") => picked.set((index + blocks.len() - 1) % blocks.len()),
            Some("ArrowDown") => picked.set((index + 1) % blocks.len()),
            Some("Enter") => insert_block(&watch, blocks[index]),
            _ => {}
        }
    });
    let show = computed(move || !choices.get().is_empty());
    when(show, move || {
        let anchor = element_ref();
        let position = {
            let editor = editor.clone();
            move || {
                revision.get();
                layout.get();
                suggestion_state(&editor.state(), SLASH)
                    .and_then(|s| editor.coords_at_pos(s.range.from))
                    .unwrap_or_default()
            }
        };
        let (x, y) = (position.clone(), position);
        let grow = popup_entrance();
        let editor = editor.clone();
        view()
            .absolute()
            .inset(px(0.0))
            .pointer_events(PointerEvents::BoxNone)
            .child(
                view()
                    .element_ref(&anchor)
                    .absolute()
                    .pointer_events(PointerEvents::None)
                    .left(move || x().origin.x)
                    .top(move || y().origin.y)
                    .size(px(1.0)),
            )
            .child(
                overlay()
                    .anchor_content(&anchor)
                    .placement(Placement::Bottom)
                    .align(Align::Start)
                    .offset(px(4.0))
                    .child(
                        view()
                            .test_id("rule-document.slash")
                            .role(AccessibilityRole::Menu)
                            .label(move || model.with(|m| m.word(Msg::RuleBlockInsert)))
                            .p_1()
                            .gap_0p5()
                            .min_w(px(scale::layout::POPUP))
                            .rounded(px(scale::radius::CONTAINER))
                            .bg(move || palette(model).raised)
                            .border_1()
                            .border_color(move || palette(model).hairline)
                            .shadow_lg()
                            .transform_origin(
                                nsh_core::TransformOrigin::parse("left top").expect("slash anchor"),
                            )
                            .bind_motion(&grow)
                            .child(dynamic(move || {
                                view().children(choices.get().into_iter().enumerate().map(
                                    |(index, block)| {
                                        let editor = editor.clone();
                                        crate::ui::button(model, "")
                                            .label_fn(move || {
                                                model.get().word(block.label()).into()
                                            })
                                            .test_id(block.test_id())
                                            .icon(block.glyph())
                                            .variant(ButtonVariant::Ghost)
                                            .size(ButtonSize::Small)
                                            .selected(move || picked.get() == index)
                                            .on_press(move || insert_block(&editor, block))
                                    },
                                ))
                            })),
                    ),
            )
    })
    .into_element()
}
