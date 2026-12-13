//! Selection formatting and link editing.
use super::popup_entrance;
use crate::ui::prelude::*;
use crate::ui::{ButtonSize, icon_button, icons};
use nsh_base::rich_editor::{
    commands::{BoxCommand, CommandRegistry},
    extensions::link::is_allowed_uri,
    view::EditorSession,
};
use precept_ui_core::i18n::Msg;
use serde_json::{Value, json};

fn command(editor: &EditorSession, name: &str, args: Value) -> Option<BoxCommand> {
    CommandRegistry::builtin()
        .make(name, &args, editor.state().schema())
        .ok()
}

pub(super) fn format_bar(
    model: Signal<Model>,
    editor: EditorSession,
    revision: Signal<u64>,
    link_open: Signal<bool>,
    first: ElementRef,
) -> AnyElement {
    let link_value = signal(String::new());
    let grow = popup_entrance();
    let mut bar = nsh_base::toolbar()
        .accessibility_label(move || Some(model.with(|m| m.word(Msg::RuleFormatToolbar)).into()))
        .test_id("rule-document.format")
        .transform_origin(nsh_core::TransformOrigin::parse("center bottom").expect("format anchor"))
        .bind_motion(&grow)
        .flex_row()
        .items_center()
        .gap_1()
        .p_1()
        .rounded(px(scale::radius::CONTAINER))
        .border_1()
        .border_color(move || palette(model).hairline)
        .bg(move || palette(model).raised)
        .shadow_lg();
    for (id, mark, glyph, label) in [
        (
            "rule-document.format.bold",
            "bold",
            icons::BOLD,
            Msg::RuleFormatBold,
        ),
        (
            "rule-document.format.italic",
            "italic",
            icons::ITALIC,
            Msg::RuleFormatItalic,
        ),
        (
            "rule-document.format.code",
            "code",
            icons::CODE,
            Msg::RuleFormatCode,
        ),
    ] {
        let (apply, active, available) = (editor.clone(), editor.clone(), editor.clone());
        let mut button = icon_button(model, glyph, move || model.with(|m| m.word(label)).into())
            .test_id(id)
            .size(ButtonSize::Small)
            .selected(move || {
                revision.get();
                active.is_active(Some(mark), None)
            })
            .disabled(move || {
                revision.get();
                command(&available, "toggleMark", json!({"name":mark}))
                    .is_none_or(|cmd| !available.can(&cmd))
            })
            .on_press(move || {
                if let Some(cmd) = command(&apply, "toggleMark", json!({"name":mark})) {
                    apply.run(&cmd);
                    apply.focus();
                }
            });
        if mark == "bold" {
            button = button.focus_ref(first);
        }
        bar = bar.child(button);
    }
    let link_editor = editor.clone();
    let link_ref = element_ref();
    bar = bar.child(
        icon_button(model, icons::CONNECTION, move || {
            model.with(|m| m.word(Msg::RuleFormatLink)).into()
        })
        .test_id("rule-document.format.link")
        .size(ButtonSize::Small)
        .selected(move || link_open.get())
        .on_press(move || {
            let value = link_editor
                .get_attributes("link")
                .get("href")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            link_value.set(value);
            link_open.set(!link_open.get());
            if link_open.get() {
                request_animation_frame(move |_| link_ref.focus());
            }
        }),
    );
    bar.child(when(link_open, move || {
        let editor = editor.clone();
        let apply = {
            let editor = editor.clone();
            move |value: &str| {
                let href = value.trim();
                let (name, args) = if href.is_empty() {
                    ("unsetMark", json!({"name":"link"}))
                } else if is_allowed_uri(href, &[]) {
                    ("setMark", json!({"name":"link", "attrs":{"href":href}}))
                } else {
                    return;
                };
                if let Some(cmd) = command(&editor, name, args) {
                    editor.run(&cmd);
                    link_open.set(false);
                    editor.focus();
                }
            }
        };
        let submit = apply.clone();
        view()
            .flex_row()
            .items_center()
            .gap_1()
            .child(
                super::super::input(model, "")
                    .test_id("rule-document.format.address")
                    .element_ref(&link_ref)
                    .label_fn(move || model.with(|m| m.word(Msg::RuleFormatLinkAddress)).into())
                    .placeholder_fn(move || {
                        model.with(|m| m.word(Msg::RuleFormatLinkAddress)).into()
                    })
                    .value(move || link_value.get())
                    .on_change(move |value| link_value.set(value.to_owned()))
                    .on_submit(submit),
            )
            .child(
                super::super::button(model, "")
                    .test_id("rule-document.format.apply")
                    .label_fn(move || {
                        model
                            .get()
                            .word(if link_value.get().trim().is_empty() {
                                Msg::RuleFormatLinkRemove
                            } else {
                                Msg::RuleFormatLinkApply
                            })
                            .into()
                    })
                    .size(ButtonSize::Small)
                    .disabled(move || {
                        !link_value.get().trim().is_empty()
                            && !is_allowed_uri(link_value.get().trim(), &[])
                    })
                    .on_press(move || apply(&link_value.get())),
            )
    }))
    .into_element()
}
