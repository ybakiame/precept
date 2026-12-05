//! Tag colors: a sheet with a swatch, confirmed count and color source
//! for each known tag. The shared picker previews the swatch during a drag
//! and saves the finished color in the desktop settings.
use crate::*;
use precept_ui_core::i18n::Msg;
use tokens::palette;
use ui::color::ColorEdit;

/// Opens the sheet from the Preferences page.
pub(crate) fn open(model: Signal<Model>) {
    model.update(|m| m.tag_colors_open = true);
}

fn row(model: Signal<Model>, tag: ReadSignal<(String, usize)>) -> AnyElement {
    let name = tag.with_untracked(|(name, _)| name.clone());
    let preview = signal(None::<Hsla>);
    let label =
        move |msg| model.with(|m| tag.with(|(name, _)| m.word(msg).replace("{tag}", name).into()));
    let picked =
        computed(move || model.with(|m| tag.with(|(name, _)| m.tag_colors.contains_key(name))));
    let color = move || {
        preview
            .get()
            .map(AdaptiveColor::from)
            .unwrap_or_else(|| tag.with(|(name, _)| ui::tag_color(model, name)))
    };
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .py_2()
        .child(ui::color_dot(color, 12.0))
        .child(
            text(format!(
                "#{}",
                precept_ui_core::presentation::sanitize(&name, 32)
            ))
            .font_weight(FontWeight::MEDIUM)
            .flex_1()
            .min_w_0(),
        )
        .child(
            text(move || {
                model.with(|m| {
                    m.word(Msg::TagColorCountAndSource)
                        .replace("{count}", &tag.with(|(_, count)| count.to_string()))
                        .replace(
                            "{source}",
                            m.word(if picked.get() {
                                Msg::TagColorChosen
                            } else {
                                Msg::TagColorGenerated
                            }),
                        )
                })
            })
            .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        )
        .child(ui::color_picker(
            model,
            move |open, anchor| {
                ui::button(model, "")
                    .test_id("tag-color-change")
                    .focus_ref(anchor)
                    .label_fn(move || model.with(|m| m.word(Msg::TagColorChange)).into())
                    .spoken(move || label(Msg::TagColorChangeOf))
                    .size(ui::ButtonSize::Small)
                    .selected(move || open.get())
            },
            move || label(Msg::TagColorOf),
            move || model.with(|m| tag.with(|(name, _)| m.tag_color(name))),
            ui::color::tag_swatches,
            move |edit| match edit {
                ColorEdit::Preview(color) => preview.set(Some(color)),
                ColorEdit::Commit(_, css) => {
                    preview.set(None);
                    tag.with_untracked(|(name, _)| model.update(|m| m.set_tag_color(name, css)));
                }
                ColorEdit::Dismiss => preview.set(None),
            },
        ))
        .child(
            ui::icon_button(model, ui::icons::RESET, move || label(Msg::TagColorResetOf))
                .test_id("tag-color-reset")
                .size(ui::ButtonSize::Small)
                .tooltip(ui::tooltip(
                    model,
                    text(move || model.with(|m| m.word(Msg::TagColorReset))),
                ))
                .disabled(move || !picked.get())
                .on_press(move || {
                    preview.set(None);
                    tag.with_untracked(|(name, _)| model.update(|m| m.reset_tag_color(name)));
                }),
        )
        .into_element()
}

pub(crate) fn panel(model: Signal<Model>) -> impl IntoElement {
    ui::sheet(model)
        .title_fn(move || model.with(|m| m.word(Msg::TagColorsTitle)).into())
        .close_fn(move || model.with(|m| m.word(Msg::TagColorsClose)).into())
        .open(move || model.with(|m| m.tag_colors_open))
        .on_close(move || model.update(|m| m.tag_colors_open = false))
        .body(move || {
            let tags = computed(move || model.with(Model::known_tags));
            view()
                .gap_3()
                .child(
                    text(move || model.with(|m| m.word(Msg::TagColorsHelp)))
                        .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .child(when(
                    move || tags.with(Vec::is_empty),
                    move || ui::empty(model, model.with_untracked(|m| m.word(Msg::TagColorsEmpty))),
                ))
                .child(each(
                    tags,
                    |(name, _)| name.clone(),
                    move |tag, _| row(model, tag),
                ))
                .into_element()
        })
}

#[cfg(test)]
mod tests {
    use nsh_core::prelude::*;
    use nsh_engine::{EngineConfig, Root};

    #[component]
    fn TagConsole() -> impl IntoElement {
        let mut model = precept_ui_core::Model::loading();
        model.section = precept_ui_core::Section::Rules;
        model.receive(Ok(precept_ui_core::Snapshot::fixture()));
        let model = signal(model);
        nsh_core::element::desktop::window()
            .id("main")
            .content(move || crate::console(model))
    }

    #[test]
    fn a_tag_color_is_picked_from_a_preset_saved_and_reset() {
        let mut cfg = EngineConfig::new(Root::of::<TagConsole>());
        cfg.viewport = Size::new(px(1080.0), px(760.0));
        cfg.environment.idiom = nsh_core::platform::Idiom::Desktop;
        cfg.environment.os = nsh_core::platform::Os::Linux;
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("id:rules.filter.tags").unwrap();
        app.press("id:rules.filter.tags").unwrap();
        app.wait_for("#git · 1").unwrap();
        app.press("id:rules.tag-colors").unwrap();
        app.wait_for("Tag colors").unwrap();
        app.wait_for("#language").unwrap();
        assert!(app.screen().shows("1 confirmed · Generated"));
        app.press("Change the color of #git").unwrap();
        app.wait_for("id:color-picker").unwrap();
        app.wait_for("Color of #git").unwrap();
        app.press("id:color-picker-swatch-1").unwrap();
        app.wait_for("1 confirmed · Chosen").unwrap();
        let field = "id:color-picker-field";
        app.clear(field).unwrap();
        app.type_text(field, "#245db5").unwrap();
        app.press_key("enter").unwrap();
        let value = app.screen().input_text(field).unwrap().unwrap().to_owned();
        assert!(value.starts_with("oklch("), "{value}");
        app.press_key("escape").unwrap();
        app.wait_for_gone("id:color-picker", std::time::Duration::from_secs(5))
            .unwrap();
        app.wait_for("Close tag colors").unwrap();
        app.press("Change the color of #git").unwrap();
        app.wait_for("id:color-picker").unwrap();
        assert_eq!(
            app.screen().input_text(field).unwrap(),
            Some(value.as_str())
        );
        app.press_key("escape").unwrap();
        app.press("Use generated color for #git").unwrap();
        app.wait_until("generated again", std::time::Duration::from_secs(5), |s| {
            !s.shows("1 confirmed · Chosen")
        })
        .unwrap();
    }
}
