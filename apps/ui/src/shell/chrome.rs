//! Custom native window chrome shared by the actual console. On macOS the
//! window keeps the system's frame with a hidden title bar: the traffic lights
//! stay at the top left, the app's own buttons and resize grip leave, and the
//! leading bar content starts after the space the traffic lights take.
use crate::*;
use nsh_core::{
    desktop::{
        ResizeEdge, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowFrameStyle, WindowMode,
    },
    element::desktop::{current_window, title_bar},
};

/// Whether the system draws the window's buttons (macOS's traffic lights).
pub(crate) const SYSTEM_CONTROLS: bool = cfg!(target_os = "macos");

/// On macOS, gives the window the system's frame with a hidden title bar of
/// the app's bar height, so the traffic lights sit in the app's top bar
/// (`nsh.json`'s frameless window elsewhere).
pub(crate) fn system_controls(attributes: &mut WindowAttributes) {
    if !SYSTEM_CONTROLS {
        return;
    }
    let mut bar = TitleBarOptions::default();
    bar.style = TitleBarStyle::Hidden;
    bar.height = Some(px(ui::scale::layout::TITLE_BAR));
    attributes.frame = Some(WindowFrameStyle::Default);
    attributes.title_bar = Some(bar);
}

/// The width the system's window buttons take at the left of the top bar
/// (zero where the app draws its own at the right).
pub(crate) fn controls_inset() -> f32 {
    if SYSTEM_CONTROLS {
        title_bar().left.0
    } else {
        0.0
    }
}
use precept_ui_core::i18n::Msg;
use tokens::palette;
// Paths are centered in a 24×24 viewBox. No font glyph metrics or baseline offset.
fn caption(
    model: Signal<Model>,
    id: &'static str,
    key: Msg,
    path: &'static str,
    destructive: bool,
    callback: impl Fn() + 'static,
) -> impl IntoElement {
    let markup = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='{path}' fill='none' stroke='currentColor' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round'/></svg>"
    );
    button()
        .test_id(id)
        .accessibility_label(move || Some(model.with(|m| m.word(key)).into()))
        .w(px(46.0))
        .h(px(ui::scale::layout::TITLE_BAR))
        .p_0()
        .flex_row()
        .items_center()
        .justify_center()
        .border_1()
        .bg(move || palette(model).background.opacity(0.0))
        .text_color(move || palette(model).muted)
        .border_color(move || palette(model).background.opacity(0.0))
        .transition_colors()
        .duration(ui::motion::ms(ui::motion::INSTANT))
        .hover(move |s| {
            if destructive {
                s.bg(palette(model).danger)
                    .text_color(palette(model).on_danger)
            } else {
                s.bg(palette(model).inset).text_color(palette(model).text)
            }
        })
        .focus(|s| s.border_color(palette(model).primary))
        .on_press(callback)
        .child(
            svg(nsh_core::element::ImageSrc::svg_markup(&markup))
                .w(px(14.0))
                .h(px(14.0)),
        )
}
/// The window's minimize, maximize/restore and close buttons, right of the
/// top bar (the app draws its own frame).
pub(crate) fn window_buttons(model: Signal<Model>) -> AnyElement {
    if SYSTEM_CONTROLS {
        return view().into_element();
    }
    let minimize = current_window();
    let close = current_window();
    view()
        .flex_row()
        .h_full()
        .flex_shrink_0()
        .child(caption(
            model,
            "window.minimize",
            Msg::Minimize,
            "M5 12H19",
            false,
            move || minimize.minimize(),
        ))
        .child(dynamic(move || {
            let maximize = current_window();
            let maximized = maximize
                .state()
                .is_some_and(|s| s.mode == WindowMode::Maximized);
            caption(
                model,
                "window.maximize",
                if maximized {
                    Msg::Restore
                } else {
                    Msg::Maximize
                },
                if maximized {
                    "M8 5H19V16M5 8H16V19H5Z"
                } else {
                    "M5 5H19V19H5Z"
                },
                false,
                move || {
                    maximize.set_mode(
                        if maximize
                            .state()
                            .is_some_and(|s| s.mode == WindowMode::Maximized)
                        {
                            WindowMode::Normal
                        } else {
                            WindowMode::Maximized
                        },
                    );
                },
            )
        }))
        .child(caption(
            model,
            "window.close",
            Msg::Close,
            "M6 6L18 18M18 6L6 18",
            true,
            move || close.close(),
        ))
        .into_element()
}
pub(crate) fn grip(model: Signal<Model>) -> AnyElement {
    // The system's frame resizes a macOS window at its edges.
    if SYSTEM_CONTROLS {
        return view().into_element();
    }
    view()
        .flex_row()
        .justify_end()
        .child(
            view()
                .w(px(18.0))
                .h(px(14.0))
                .window_resize(ResizeEdge::BottomRight)
                .test_id("window.resize")
                .accessible(true)
                .label(move || model.with(|m| m.word(Msg::Resize)))
                .child(
                    text("◢")
                        .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        )
        .into_element()
}
