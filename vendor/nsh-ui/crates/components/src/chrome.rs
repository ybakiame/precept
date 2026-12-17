//! Shared desktop surfaces and compact semantic tabs.
use crate::{Selection, SurfacePalette, motion, segment};
use nsh_base::{TabElement, TabsElement, tab, tabs};
use nsh_core::{element::StyleRefinement, prelude::*};

fn raised(
    style: StyleRefinement,
    palette: impl Fn() -> SurfacePalette + Copy + 'static,
    radius: impl Fn() -> Length + 'static,
) -> StyleRefinement {
    style
        .bg(move || palette().raised)
        .border_1()
        .border_color(move || palette().hairline)
        .rounded(radius)
}

pub fn popup_surface(
    style: StyleRefinement,
    palette: impl Fn() -> SurfacePalette + Copy + 'static,
    radius: impl Fn() -> Length + 'static,
) -> StyleRefinement {
    raised(style, palette, radius).shadow_lg()
}

pub fn dialog_surface(
    style: StyleRefinement,
    palette: impl Fn() -> SurfacePalette + Copy + 'static,
    radius: impl Fn() -> Length + 'static,
) -> StyleRefinement {
    raised(style, palette, radius).shadow_xl()
}

pub fn hairline_h(palette: impl Fn() -> SurfacePalette + 'static) -> AnyElement {
    view()
        .flex_shrink_0()
        .w_full()
        .h(px(1.))
        .bg(move || palette().hairline)
        .into_element()
}

pub fn hairline_v(palette: impl Fn() -> SurfacePalette + 'static) -> AnyElement {
    view()
        .flex_shrink_0()
        .self_stretch()
        .w(px(1.))
        .bg(move || palette().hairline)
        .into_element()
}

pub fn section_header(
    title: impl Into<SharedString>,
    count: Option<usize>,
    palette: impl Fn() -> SurfacePalette + Copy + 'static,
) -> AnyElement {
    let muted = move || palette().muted;
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            text(title.into())
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(muted),
        )
        .children(count.map(|n| {
            text(n.to_string())
                .font_family("monospace")
                .tabular_nums()
                .text_size(px(12.))
                .text_color(muted)
        }))
        .into_element()
}

const INSET: f32 = 2.;

fn inner_radius(outer: f32) -> Length {
    px((outer - INSET).max(0.)).into()
}

/// Pass the same outer radius in points to the bar and its tabs.
/// The native builder accepts host test IDs and disabled bindings.
pub fn segmented_tab(
    label: impl Fn() -> SharedString + Clone + 'static,
    selected: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
    palette: impl Fn() -> SurfacePalette + Copy + 'static,
    radius: impl Fn() -> f32 + 'static,
) -> TabElement {
    let spoken = label.clone();
    segment(tab(), Selection::Indicator, selected, move || {
        palette().segment_colors()
    })
    .selected(selected)
    .accessibility_label(move || Some(spoken()))
    .on_press(on_press)
    .px_2p5()
    .py_0p5()
    .min_h(px(26.))
    .rounded(move || inner_radius(radius()))
    .duration(|| motion::duration(motion::INSTANT_MS, reduce_motion()))
    .focus_visible(move |s| s.ring(px(2.)).ring_color(move || palette().primary))
    .style_when(selected, |s| s.font_weight(FontWeight::SEMIBOLD))
    .child(text(label).text_size(px(12.)).text_color(move || {
        let p = palette();
        if selected() { p.text } else { p.muted }
    }))
}

/// Append segmented tabs with `.child(...)`. NSH owns focus and indicator motion.
///
/// ```no_run
/// use nsh_core::prelude::*;
/// use nsh_ui_components::{SurfacePalette, chrome::{segmented_bar, segmented_tab}};
///
/// fn layout_picker(palette: impl Fn() -> SurfacePalette + Copy + 'static) -> AnyElement {
///     let split = signal(true);
///     let radius = || 6.0;
///     segmented_bar(|| "Diff layout".into(), palette, radius)
///         .child(segmented_tab(|| "Split".into(), move || split.get(),
///             move || split.set(true), palette, radius).test_id("diff-split"))
///         .child(segmented_tab(|| "Unified".into(), move || !split.get(),
///             move || split.set(false), palette, radius).test_id("diff-unified"))
///         .into_element()
/// }
/// ```
pub fn segmented_bar(
    label: impl Fn() -> SharedString + 'static,
    palette: impl Fn() -> SurfacePalette + Copy + 'static,
    radius: impl Fn() -> f32 + Copy + 'static,
) -> TabsElement {
    tabs()
        .accessibility_label(move || Some(label()))
        .flex_row()
        .self_start()
        .gap(px(INSET))
        .p(px(INSET))
        .rounded(move || px(radius()))
        .border_1()
        .border_color(move || palette().hairline)
        .bg(move || palette().inset)
        .indicator_style(move |s| {
            s.top(px(INSET))
                .bottom(px(INSET))
                .rounded(move || inner_radius(radius()))
                .bg(move || palette().panel)
                .shadow_xs()
        })
}
