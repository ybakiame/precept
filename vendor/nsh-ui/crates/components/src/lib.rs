//! Shared NSH presentation. The underlying tab or radio retains keyboard and accessibility semantics.
use nsh_core::element::ComponentBuilder;
use nsh_core::prelude::Styled;
pub use nsh_ui_theme::{SegmentColors, Selection, mix, motion};

/// Center the contents and resolve pointer states from the live palette.
pub fn segment<C: Styled + ComponentBuilder>(
    control: C,
    selection: Selection,
    selected: impl Fn() -> bool + Clone + 'static,
    colors: impl Fn() -> SegmentColors + Clone + 'static,
) -> C {
    let hover_selected = selected.clone();
    let hover_colors = colors.clone();
    control
        .items_center()
        .justify_center()
        .transition_colors()
        .hover(move |s| s.bg(move || hover_colors().fill(selection, hover_selected(), false)))
        .active(move |s| s.bg(move || colors().fill(selection, selected(), true)))
}

use nsh_base::{SliderElement, SliderValue};
use nsh_core::prelude::{AdaptiveColor, SharedString, px};

/// Live application tokens for a single-value slider.
#[derive(Clone, Copy)]
pub struct SliderColors {
    pub track: AdaptiveColor,
    pub border: AdaptiveColor,
    pub primary: AdaptiveColor,
    pub thumb: AdaptiveColor,
}

/// Keep intermediate changes separate from committed values. The host owns
/// the automation ID, surrounding layout and motion policy.
pub fn slider(
    (min, max, step): (f64, f64, f64),
    value: impl Fn() -> f64 + 'static,
    disabled: impl Fn() -> bool + 'static,
    label: impl Fn() -> SharedString + 'static,
    preview: impl Fn(f64) + 'static,
    commit: impl Fn(f64) + 'static,
    style: SliderStyle<
        impl Fn() -> SliderColors + Copy + 'static,
        impl Fn() -> f32 + Copy + 'static,
    >,
) -> SliderElement {
    let SliderStyle {
        colors,
        thickness,
        duration,
    } = style;
    nsh_base::slider()
        .value(move || Some(SliderValue::Single(value())))
        .min(min)
        .max(max)
        .step(step)
        .disabled(disabled)
        .accessibility_label(move || Some(label()))
        .on_change(move |v: &SliderValue| preview(v.start()))
        .on_change_end(move |v: &SliderValue| commit(v.start()))
        .w_full()
        .track_style(|s| s.w_full().h(px(24.0)).justify_center())
        .indicator_style(move |s| {
            s.w_full()
                .h(px(thickness))
                .rounded_full()
                .bg(move || colors().track)
                .border_1()
                .border_color(move || colors().border)
        })
        .range_style(move |s| s.h_full().rounded_full().bg(move || colors().primary))
        .thumb_style(move |s| {
            s.size(px(16.0))
                .rounded_full()
                .bg(move || colors().thumb)
                .border_2()
                .border_color(move || colors().primary)
                .shadow_sm()
                .transition_transform()
                .duration(duration)
                .ring_color(move || colors().primary.opacity(0.55))
        })
        .thumb_class("focus-visible:ring-2")
}

pub struct SliderStyle<C, D> {
    pub colors: C,
    pub thickness: f32,
    pub duration: D,
}
pub mod picker;

pub mod appearance;
