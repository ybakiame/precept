//! Visual samples are non-interactive. Host buttons own focus and selection.
use nsh_core::prelude::*;
use nsh_ui_palette::{Style, VisualStyle};

pub fn miniature(
    style: VisualStyle,
    [background, sidebar, primary, muted]: [AdaptiveColor; 4],
) -> AnyElement {
    view()
        .w_full()
        .h(px(72.))
        .rounded(px(style.radii().small))
        .overflow_hidden()
        .flex_row()
        .bg(background)
        .child(
            view()
                .w(px(38.))
                .h_full()
                .p(px(7.))
                .flex_col()
                .gap(px(5.))
                .bg(sidebar)
                .child(view().size(px(7.)).rounded(px(2.)).bg(primary))
                .child(match style {
                    VisualStyle::Styled(Style::Midnight) => view().w(px(3.)).h(px(10.)).bg(primary),
                    VisualStyle::Styled(Style::Minimal) => view().w(px(16.)).h(px(2.)).bg(primary),
                    _ => view()
                        .h(px(10.))
                        .rounded(px(style.radii().control))
                        .bg(primary.opacity(0.28)),
                })
                .children((0..4).map(move |n| {
                    view().h(px(3.)).rounded_full().bg(if n == 0 {
                        primary
                    } else {
                        muted.opacity(0.3)
                    })
                })),
        )
        .child(
            view()
                .flex_1()
                .p(px(6.))
                .flex_col()
                .gap(px(7.))
                .justify_center()
                .child(view().h(px(5.)).rounded_full().bg(primary.opacity(0.65)))
                .child(
                    view()
                        .w(px(46.))
                        .h(px(3.))
                        .rounded_full()
                        .bg(muted.opacity(0.4)),
                )
                .child(
                    view()
                        .h(px(22.))
                        .rounded(px(style.radii().small))
                        .bg(primary.opacity(0.16)),
                ),
        )
        .into_element()
}

pub fn palette_card(
    background: AdaptiveColor,
    ink: AdaptiveColor,
    dots: [AdaptiveColor; 5],
) -> AnyElement {
    view()
        .w_full()
        .h(px(64.))
        .p_2()
        .gap_2()
        .justify_between()
        .bg(background)
        .child(
            text("Aa")
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(14.))
                .text_color(ink),
        )
        .child(
            view()
                .flex_row()
                .gap_1p5()
                .children(dots.map(|color| view().size(px(9.)).rounded_full().bg(color))),
        )
        .into_element()
}

pub fn swatch(
    size: f32,
    selected: impl Fn() -> bool + Copy + 'static,
    custom: bool,
    colors: impl Fn() -> [AdaptiveColor; 2] + 'static,
) -> AnyElement {
    let colors = computed(colors);
    view()
        .size(px(size))
        .p(px(2.))
        .rounded_full()
        .border(px(2.))
        .border_color(move || {
            if selected() {
                nsh_base::theme().primary
            } else {
                nsh_base::theme().card
            }
        })
        .child(
            view()
                .w_full()
                .flex_1()
                .rounded_full()
                .items_center()
                .justify_center()
                .bg(move || colors.get()[0])
                .child(when(selected, move || {
                    view()
                        .test_id("theme-checkmark")
                        .child(text("✓").text_color(move || colors.get()[1]))
                }))
                .child(when(
                    move || custom && !selected(),
                    move || text("+").text_color(move || colors.get()[1]),
                )),
        )
        .into_element()
}

pub fn navigation_mark(style: VisualStyle, color: AdaptiveColor) -> AnyElement {
    let bar = view()
        .absolute()
        .rounded_full()
        .bg(color)
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true);
    match style {
        VisualStyle::Styled(Style::Midnight) => bar
            .test_id("nav-active-rail")
            .left(px(0.))
            .top(px(6.))
            .bottom(px(6.))
            .w(px(3.))
            .into_element(),
        VisualStyle::Styled(Style::Minimal) => bar
            .test_id("nav-active-underline")
            .left(px(40.))
            .bottom(px(2.))
            .w(px(22.))
            .h(px(2.))
            .into_element(),
        _ => view().absolute().size(px(0.)).into_element(),
    }
}
