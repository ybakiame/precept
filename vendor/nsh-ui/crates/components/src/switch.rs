//! Controlled switches. The host applies the value reported by the native control.
use crate::{Palette, motion};
use nsh_base::SwitchElement;
use nsh_core::prelude::*;

pub fn switch(
    palette: impl Palette,
    label: impl Fn() -> SharedString + 'static,
    checked: impl Fn() -> bool + 'static,
    disabled: impl Fn() -> bool + 'static,
    on_change: impl Fn(bool) + 'static,
) -> SwitchElement {
    let duration = || motion::duration(motion::FAST_MS, reduce_motion());
    nsh_base::switch()
        .checked(checked)
        .disabled(disabled)
        .accessibility_label(move || Some(label()))
        .on_change(move |next: &bool| on_change(*next))
        .track_style(move |s| {
            s.w(px(34.))
                .h(px(20.))
                .flex_shrink_0()
                .rounded_full()
                .justify_center()
                .border_1()
                .border_color(move || palette().border)
                .bg(move || palette().inset)
                .transition_colors()
                .duration(duration)
                .checked(move |s| {
                    s.bg(move || palette().primary)
                        .border_color(move || palette().primary)
                })
        })
        .thumb_style(move |s| {
            s.size(px(14.))
                .ml(px(2.))
                .rounded_full()
                .shadow_sm()
                .bg(move || palette().muted)
                .transition()
                .duration(duration)
                .ease_out()
                .checked(move |s| s.translate_x(px(14.)).bg(move || palette().on_primary))
        })
        .rounded_full()
        .disabled_style(|s| s.opacity(0.45))
        .focus_visible(move |s| {
            s.ring(px(2.))
                .ring_color(move || palette().primary.opacity(0.55))
        })
}

/// The label inherits the switch's text size and shares its activation target.
pub fn labeled_switch(
    palette: impl Palette,
    label: impl Fn() -> SharedString + 'static,
    checked: impl Fn() -> bool + 'static,
    disabled: impl Fn() -> bool + 'static,
    on_change: impl Fn(bool) + 'static,
) -> SwitchElement {
    let label = computed(label);
    switch(palette, move || label.get(), checked, disabled, on_change)
        .flex_row()
        .items_center()
        .gap_2()
        .text_size(px(14.))
        .child(text(move || label.get()).text_color(move || palette().text))
}
