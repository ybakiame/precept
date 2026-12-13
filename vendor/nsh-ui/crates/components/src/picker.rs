//! Shared OKLCH editor. The host supplies the popover, draft and save policy.
use nsh_base::{ColorChannel, ColorFieldElement, ColorFormat, ColorPickerElement, ColorSpace};
use nsh_core::{element::StyleRefinement, prelude::*};

pub fn picker() -> ColorPickerElement {
    nsh_base::color_picker().format(ColorFormat::Oklch)
}

pub fn field(label: impl Fn() -> SharedString + 'static) -> ColorFieldElement {
    nsh_base::color_field()
        .format(ColorFormat::Oklch)
        .accessibility_label(move || Some(label()))
        .w_full()
        .border_1()
}

#[derive(Clone, Copy)]
pub struct Colors {
    pub muted: AdaptiveColor,
    pub raised: AdaptiveColor,
    pub border: AdaptiveColor,
}

#[derive(Clone, Copy)]
pub enum Label {
    Area,
    Lightness,
    Chroma,
    Hue,
}

/// A saturation/value plane followed by three keyboard-accessible channels.
/// The last argument sets label width and channel hit height in points.
/// Use live tokens so a draft can re-theme the window without losing focus.
pub fn controls(
    label: impl Fn(Label) -> SharedString + Copy + 'static,
    colors: impl Fn() -> Colors + Copy + 'static,
    radius: impl Fn() -> Length + Copy + 'static,
    caption: impl Fn() -> Length + Copy + 'static,
    (label_width, channel_height): (f32, f32),
) -> impl IntoElement {
    let thumb = move |s: StyleRefinement| {
        s.size(px(16.0))
            .rounded_full()
            .border_2()
            .border_color(move || colors().raised)
            .ring(px(1.0))
            .ring_color(move || colors().border)
            .shadow_md()
    };
    let channels = [
        (
            "color-picker-lightness",
            Label::Lightness,
            ColorChannel::Lightness,
        ),
        ("color-picker-chroma", Label::Chroma, ColorChannel::Chroma),
        ("color-picker-hue", Label::Hue, ColorChannel::Hue),
    ];
    view()
        .w_full()
        .flex_col()
        .gap_2()
        .child(
            nsh_base::color_area()
                .test_id("color-picker-area")
                .accessibility_label(move || Some(label(Label::Area)))
                .w_full()
                .h_32()
                .fill_thumb(true)
                .panel_style(move |s| s.rounded(radius))
                .thumb_style(thumb)
                .thumb_class("focus-visible:ring-2"),
        )
        .children(channels.map(|(id, key, channel)| {
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(move || label(key))
                        .w(px(label_width))
                        .flex_shrink_0()
                        .text_size(caption)
                        .text_color(move || colors().muted),
                )
                .child(
                    nsh_base::color_slider()
                        .test_id(id)
                        .color_space(ColorSpace::Oklch)
                        .channel(channel)
                        .accessibility_label(move || Some(label(key)))
                        .flex_1()
                        .h(px(channel_height))
                        .px_2()
                        .justify_center()
                        .fill_thumb(true)
                        .track_style(|s| s.h_2p5().rounded_full())
                        .thumb_style(thumb)
                        .thumb_class("focus-visible:ring-2"),
                )
        }))
}

/// Deliver the latest draft once per frame. Passing None cancels a pending
/// preview when the host commits, discards or replaces the draft.
pub fn frame_preview<T: 'static>(apply: impl Fn(T) + Copy + 'static) -> impl Fn(Option<T>) + Copy {
    let pending = stored(None::<T>);
    let scheduled = stored(false);
    move |value: Option<T>| {
        let cancel = value.is_none();
        pending.replace(value);
        if cancel || scheduled.replace(true) {
            return;
        }
        request_animation_frame(move |_| {
            scheduled.replace(false);
            if let Some(next) = pending.replace(None) {
                apply(next);
            }
        });
    }
}

/// A named swatch with a stable slot ID and a visible keyboard focus ring.
pub fn swatch(
    index: usize,
    color: Hsla,
    label: SharedString,
    colors: impl Fn() -> Colors + Copy + 'static,
    focus: impl Fn() -> AdaptiveColor + Copy + 'static,
) -> nsh_base::ColorSwatchElement {
    nsh_base::color_swatch()
        .test_id(&format!("color-picker-swatch-{index}"))
        .color(color)
        .accessibility_label(Some(label))
        .size(px(24.0))
        .rounded_full()
        .border_2()
        .border_color(move || colors().raised)
        .selected_style(move |s| s.border_color(colors().muted))
        .hover(move |s| s.border_color(move || colors().border))
        .focus_visible(move |s| s.ring(px(2.0)).ring_color(focus()))
}
