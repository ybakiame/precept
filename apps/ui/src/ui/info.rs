//! An info button that opens a short explanation in a popover anchored to it,
//! so long help does not crowd the page. The explanation is supplementary: a
//! page stays usable without opening it.
use super::prelude::*;
use nsh_base::popover;

/// The shared tooltip surface, shown by its trigger on hover or keyboard focus.
pub fn tooltip(model: Signal<Model>, content: impl IntoElement) -> nsh_base::TooltipElement {
    nsh_base::tooltip()
        .placement(Placement::Top)
        .offset(px(6.0))
        .margin(px(8.0))
        .max_w(px(scale::layout::TOAST))
        .p_3()
        .rounded(px(scale::radius::CONTAINER))
        .border_1()
        .border_color(move || palette(model).hairline)
        .bg(move || palette(model).raised)
        .shadow_lg()
        .transition()
        .duration(motion::ms(motion::INSTANT))
        .starting_style(|s| s.opacity(0.0))
        .ending_style(|s| s.opacity(0.0))
        .child(content)
}

/// The tooltip body for an exact absolute time (`CAPTION`, monospace).
fn absolute_tip(model: Signal<Model>, absolute: String) -> nsh_base::TooltipElement {
    tooltip(
        model,
        text(absolute)
            .font_family(super::fonts::UI_MONO)
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).text),
    )
}

/// A relative timestamp (`CAPTION`, `muted`) from the shared formatter
/// ([`precept_ui_core::presentation::relative_ms`]) whose tooltip carries the
/// exact absolute UTC time.
pub fn time_label(
    model: Signal<Model>,
    formatted: precept_ui_core::presentation::FormattedTime,
) -> AnyElement {
    time_label_styled(model, formatted, false)
}

/// [`time_label`] in monospace tabular figures (aligned timeline columns).
pub fn time_label_mono(
    model: Signal<Model>,
    formatted: precept_ui_core::presentation::FormattedTime,
) -> AnyElement {
    time_label_styled(model, formatted, true)
}

fn time_label_styled(
    model: Signal<Model>,
    formatted: precept_ui_core::presentation::FormattedTime,
    mono: bool,
) -> AnyElement {
    let mut label = text(formatted.relative)
        .text_size(px(scale::text::CAPTION))
        .text_color(move || palette(model).muted);
    if mono {
        label = label.font_family(super::fonts::UI_MONO).tabular_nums();
    }
    view()
        .flex_shrink_0()
        .child(label)
        .tooltip(absolute_tip(model, formatted.absolute))
        .into_element()
}

/// A truncating caption sentence that carries a relative time (e.g. "Read
/// context 2 min ago"), with the exact absolute UTC time in its tooltip.
pub fn time_text(
    model: Signal<Model>,
    label_text: impl Into<SharedString>,
    absolute: impl Into<String>,
) -> AnyElement {
    view()
        .min_w_0()
        .child(
            text(label_text.into())
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .truncate(),
        )
        .tooltip(absolute_tip(model, absolute.into()))
        .into_element()
}

/// Wraps `child` with the shared tooltip showing `tip_text`.
pub fn with_tooltip(
    model: Signal<Model>,
    child: impl IntoElement,
    tip_text: impl Fn() -> SharedString + 'static,
) -> AnyElement {
    view()
        .child(child)
        .tooltip(tooltip(
            model,
            text(tip_text)
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).text),
        ))
        .into_element()
}

const INFO: &str = "M12 21A9 9 0 1 0 12 3A9 9 0 1 0 12 21M12 11V16M12 8V8.01";

/// An info button named `label` (what it explains) showing `body`.
pub fn info(
    model: Signal<Model>,
    label: impl Fn() -> SharedString + 'static,
    body: impl Fn() -> SharedString + 'static,
) -> impl IntoElement {
    let label = std::rc::Rc::new(label);
    let spoken = label.clone();
    popover()
        .offset(px(6.0))
        .margin(px(8.0))
        .trigger(
            view()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(move || spoken())
                .focusable(true)
                .size(px(scale::control::SM))
                .items_center()
                .justify_center()
                .rounded(px(scale::radius::CONTROL))
                .text_color(move || palette(model).muted)
                .transition_colors()
                .duration(motion::ms(motion::INSTANT))
                .hover(move |s| s.bg(palette(model).inset).text_color(palette(model).text))
                .focus_visible(move |s| s.border_1().border_color(palette(model).primary))
                .child(icon::glyph(INFO, scale::icon::MD)),
        )
        .child(
            view()
                .max_w(px(320.0))
                .p_3()
                .gap_1()
                .rounded(px(scale::radius::CONTAINER))
                .border_1()
                .border_color(move || palette(model).hairline)
                .bg(move || palette(model).raised)
                .shadow_lg()
                .child(
                    text(move || label())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(scale::text::BODY)),
                )
                .child(
                    text(body)
                        .text_size(px(scale::text::BODY))
                        .text_color(move || palette(model).muted),
                ),
        )
}
