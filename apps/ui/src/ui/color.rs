//! Data colors and the app's color picker.
//!
//! A tag's color is the operator's data, not a theme role: it is parsed from
//! its CSS text (`oklch()`, hex, `rgb()`, `hsl()`) and used only as a dot and
//! a light tint behind theme text, so a chip stays readable in every theme
//! and its meaning stays in its name.
//!
//! [`color_picker`] styles the semantic `nsh/base` ColorPicker: a saturation
//! and brightness area, OKLCH channel sliders, a CSS color field and preset
//! swatches in an anchored popover.
use super::prelude::*;
use nsh_base::{
    ColorChannel, ColorFormat, ColorPickerEvent, ColorSpace, OpenChangeReason, PopoverEvent,
    color_area, color_field, color_picker as base_color_picker, color_slider, color_swatch,
    popover,
};
use nsh_core::{Color, element::StyleRefinement};
use precept_ui_core::i18n::Msg;
use std::rc::Rc;
use std::str::FromStr;

/// `text` as a color, the same in light and dark (data, not a role).
pub fn data_color(text: &str) -> Option<AdaptiveColor> {
    let c = Hsla::from(Rgba::from_str(text.trim()).ok()?);
    Some(AdaptiveColor::new(c, c))
}

/// A picker's changes. The CSS text preserves the OKLCH channels NSH reports.
pub enum ColorEdit<'a> {
    Preview(Hsla),
    Commit(Hsla, &'a str),
    Dismiss,
}

/// The RGB channels of a picker's color as an opaque theme seed.
pub fn seed_rgb(color: Hsla) -> u32 {
    Color::from(color).0 >> 8
}

/// The color `tag` shows now (its chosen color, else its generated one).
pub fn tag_color(model: Signal<Model>, tag: &str) -> AdaptiveColor {
    let chosen = model.with(|m| m.tag_color(tag));
    data_color(&chosen)
        .or_else(|| data_color(&precept_ui_core::tag_colors::generated(tag)))
        .unwrap_or_else(|| palette(model).muted)
}

/// A round dot of `color`.
pub fn color_dot(color: impl Fn() -> AdaptiveColor + 'static, size: f32) -> impl IntoElement {
    view()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(scale::radius::PILL))
        .bg(color)
}

/// A tile showing a seed's current-mode swatch and both color values.
pub fn seed_tile(
    model: Signal<Model>,
    id: &'static str,
    open: Signal<bool>,
    title: impl Fn() -> SharedString + Clone + 'static,
    seed: impl Fn() -> String + Clone + 'static,
    shown: impl Fn() -> String + Clone + 'static,
    swatch: impl Fn() -> AdaptiveColor + 'static,
) -> nsh_base::ButtonElement {
    let spoken = title.clone();
    let hint = {
        let (seed, shown) = (seed.clone(), shown.clone());
        move || Some(format!("{}. {}", seed(), shown()).into())
    };
    super::choice::choice_button(model, move || open.get())
        .w_full()
        .min_w_0()
        .test_id(id)
        .accessibility_label(move || Some(spoken()))
        .accessibility_hint(hint)
        .child(
            view()
                .h(px(scale::control::LG))
                .w_full()
                .rounded(px(scale::radius::CONTROL))
                .border_1()
                .border_color(move || palette(model).hairline)
                .bg(swatch),
        )
        .child(
            view()
                .gap_0p5()
                .px_1()
                .child(
                    text(title)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || palette(model).text),
                )
                .child(
                    text(seed)
                        .font_family(super::fonts::UI_MONO)
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .child(
                    text(shown)
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        )
}

/// A picker thumb: a round handle ringed in the raised surface.
fn thumb(s: StyleRefinement, model: Signal<Model>) -> StyleRefinement {
    s.size(px(scale::icon::MD))
        .rounded(px(scale::radius::PILL))
        .border_2()
        .border_color(move || palette(model).raised)
        .ring(px(1.0))
        .ring_color(move || palette(model).border)
        .shadow_md()
}

fn channel(
    model: Signal<Model>,
    id: &'static str,
    label: Msg,
    channel: ColorChannel,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            text(move || model.with(|m| m.word(label)))
                .w_20()
                .flex_shrink_0()
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(
            color_slider()
                .test_id(id)
                .color_space(ColorSpace::Oklch)
                .channel(channel)
                .accessibility_label(move || Some(model.with(|m| m.word(label)).into()))
                .flex_1()
                .h(px(scale::control::SM))
                .px_2()
                .justify_center()
                .fill_thumb(true)
                .track_style(|s| s.h_2p5().rounded(px(scale::radius::PILL)))
                .thumb_style(move |s| thumb(s, model))
                .thumb_class("focus-visible:ring-2"),
        )
}

/// The quick colors for a tag, at the generated lightness and chroma.
pub fn tag_swatches() -> Vec<(Hsla, SharedString)> {
    (0..10)
        .filter_map(|i| {
            let css = format!("oklch(68% 0.13 {})", i * 36);
            data_color(&css).map(|color| (color.light, css.into()))
        })
        .collect()
}

/// An anchored picker, with the trigger's open state available for styling.
pub fn color_picker<T: IntoElement>(
    model: Signal<Model>,
    trigger: impl FnOnce(Signal<bool>, ElementRef) -> T,
    title: impl Fn() -> SharedString + 'static,
    value: impl Fn() -> String + 'static,
    swatches: impl Fn() -> Vec<(Hsla, SharedString)> + 'static,
    on_edit: impl Fn(ColorEdit<'_>) + 'static,
) -> impl IntoElement {
    let open = signal(false);
    let changed = stored(false);
    let field = element_ref();
    let anchor = element_ref();
    let on_edit = Rc::new(on_edit);
    let preview = on_edit.clone();
    let commit = on_edit.clone();
    let apply_popup = super::menu::popup(model);
    popover()
        .open(move || Some(open.get()))
        .placement(Placement::Bottom)
        .align(Align::Start)
        .offset(px(4.0))
        .margin(px(8.0))
        .on_open_change(move |e: &PopoverEvent| {
            if let PopoverEvent::OpenChange(next, reason) = e {
                open.set(*next);
                if !next {
                    changed.replace(false);
                    on_edit(ColorEdit::Dismiss);
                    if *reason == OpenChangeReason::Cancel {
                        anchor.focus();
                    }
                }
            }
        })
        .on_open(move || field.focus())
        .popup_style(move |s| apply_popup(s).p_3())
        .popup_starting_style(|s| s.opacity(0.0).scale(motion::ENTER))
        .popup_ending_style(|s| s.opacity(0.0).duration(motion::BASE).ease_in())
        .trigger(trigger(open, anchor))
        .child(
            base_color_picker()
                .test_id("color-picker")
                .w(px(scale::layout::COLOR_PICKER))
                .gap_2()
                .value(move || data_color(&value()).map(|c| c.light))
                .format(ColorFormat::Oklch)
                .on_change(move |e: &ColorPickerEvent| {
                    if let ColorPickerEvent::Change(color, _) = e
                        && open.get_untracked()
                    {
                        changed.replace(true);
                        preview(ColorEdit::Preview(*color));
                    }
                })
                .on_change_end(move |e: &ColorPickerEvent| {
                    if let ColorPickerEvent::ChangeEnd(color, css) = e
                        && changed.replace(false)
                    {
                        commit(ColorEdit::Commit(*color, css));
                    }
                })
                .child(
                    text(title)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || palette(model).text),
                )
                .child(
                    color_area()
                        .test_id("color-picker-area")
                        .accessibility_label(move || {
                            Some(model.with(|m| m.word(Msg::ColorArea)).into())
                        })
                        .w_full()
                        .h_32()
                        .fill_thumb(true)
                        .panel_style(|s| s.rounded(px(scale::radius::CONTROL)))
                        .thumb_style(move |s| thumb(s, model))
                        .thumb_class("focus-visible:ring-2"),
                )
                .child(channel(
                    model,
                    "color-picker-lightness",
                    Msg::ColorLightness,
                    ColorChannel::Lightness,
                ))
                .child(channel(
                    model,
                    "color-picker-chroma",
                    Msg::ColorChroma,
                    ColorChannel::Chroma,
                ))
                .child(channel(
                    model,
                    "color-picker-hue",
                    Msg::ColorHue,
                    ColorChannel::Hue,
                ))
                .child(
                    color_field()
                        .test_id("color-picker-field")
                        .element_ref(&field)
                        .format(ColorFormat::Oklch)
                        .accessibility_label(move || {
                            Some(model.with(|m| m.word(Msg::ColorValue)).into())
                        })
                        .w_full()
                        .h(px(scale::control::MD))
                        .px_3()
                        .border_1()
                        .rounded(px(scale::radius::CONTROL))
                        .bg(move || palette(model).inset)
                        .text_color(move || palette(model).text)
                        .text_size(scale::text::sized(scale::text::BODY))
                        .font_family(super::fonts::UI_MONO)
                        .border_color(move || palette(model).border)
                        .focus(move |s| {
                            s.border_color(palette(model).primary)
                                .ring(px(3.0))
                                .ring_color(palette(model).primary.opacity(0.25))
                        }),
                )
                .child(dynamic(move || {
                    view().flex_row().flex_wrap().gap_1p5().children(
                        swatches()
                            .into_iter()
                            .enumerate()
                            .map(|(index, (color, label))| {
                                color_swatch()
                                    .test_id(&format!("color-picker-swatch-{index}"))
                                    .color(color)
                                    .accessibility_label(Some(label))
                                    .size(px(scale::control::SM))
                                    .rounded(px(scale::radius::PILL))
                                    .border_2()
                                    .border_color(move || palette(model).raised)
                                    .selected_style(move |s| s.border_color(palette(model).text))
                                    .hover(move |s| s.border_color(move || palette(model).border))
                                    .active(move |s| s.scale(motion::press()))
                                    .focus_visible(move |s| {
                                        s.ring(px(2.0)).ring_color(palette(model).primary)
                                    })
                            }),
                    )
                })),
        )
}
