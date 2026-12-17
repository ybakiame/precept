//! The app's `NavItem`: one sidebar destination. A ghost button that fills
//! the sidebar's width, with its icon in a fixed lane and one persistent
//! selected fill and style-specific marker. Keyboard, focus ring and press
//! feedback are the button's.
use super::prelude::*;
use super::{ButtonVariant, button};

pub struct NavIdentity {
    id: &'static str,
    icon_path: &'static str,
    number: Option<u8>,
}

impl NavIdentity {
    pub const fn new(id: &'static str, icon_path: &'static str) -> Self {
        Self {
            id,
            icon_path,
            number: None,
        }
    }

    /// Identity and number of one Runtime checks step.
    pub const fn step(id: &'static str, icon_path: &'static str, number: u8) -> Self {
        Self {
            id,
            icon_path,
            number: Some(number),
        }
    }
}

/// A destination: its icon path, a label that stays current, whether it is the
/// current one and what choosing it does.
pub fn nav_item(
    model: Signal<Model>,
    identity: NavIdentity,
    label: impl Fn() -> SharedString + 'static,
    selected: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button(model, "")
        .test_id(identity.id)
        .label_fn(label)
        .variant(ButtonVariant::Ghost)
        .icon(identity.icon_path)
        .accent_selected_icon()
        .blur_on_pointer_press()
        .full_width()
        .selected(selected)
        .quiet_selection(move || !compact())
        .on_press(on_press)
}

/// A destination with a trailing status cue (such as a completion check or
/// attention dot) in the fixed trailing lane.
pub fn nav_item_trailing(
    model: Signal<Model>,
    identity: NavIdentity,
    label: impl Fn() -> SharedString + 'static,
    trailing: impl IntoElement,
    selected: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button(model, "")
        .test_id(identity.id)
        .label_fn(label)
        .variant(ButtonVariant::Ghost)
        .icon(identity.icon_path)
        .accent_selected_icon()
        .blur_on_pointer_press()
        .full_width()
        .selected(selected)
        .quiet_selection(move || !compact())
        .trailing(trailing)
        .on_press(on_press)
}

/// A destination with work waiting: a count pill in the trailing lane while
/// `count` is known and above zero (it pops in when the count changes), and
/// `spoken` naming the count for screen readers ("To review, 3 waiting").
pub fn nav_item_counted(
    model: Signal<Model>,
    identity: NavIdentity,
    label: impl Fn() -> SharedString + 'static,
    count: impl Fn() -> Option<i64> + 'static,
    spoken: impl Fn() -> SharedString + 'static,
    selected: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let count = computed(count);
    let pill = dynamic(move || {
        let Some(n) = count.get() else {
            return super::nothing();
        };
        view()
            .bind_motion(&motion::pop())
            .child(shared_ui::nav::nav_count_pill(
                move || super::tokens::surface_palette(model),
                move || n as usize,
            ))
            .into_element()
    });
    button(model, "")
        .test_id(identity.id)
        .label_fn(label)
        .spoken(spoken)
        .variant(ButtonVariant::Ghost)
        .icon(identity.icon_path)
        .accent_selected_icon()
        .blur_on_pointer_press()
        .full_width()
        .selected(selected)
        .quiet_selection(move || !compact())
        .trailing(pill)
        .on_press(on_press)
}

/// A Runtime checks step tab: a numbered or completed disc, label, live detail
/// line and selected border. The completion check grows in once.
pub fn step_item(
    model: Signal<Model>,
    identity: NavIdentity,
    label: impl Fn() -> SharedString + 'static,
    detail: impl Fn() -> SharedString + 'static,
    selected: impl Fn() -> bool + 'static,
    done: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let number = identity.number.expect("step identity requires a number");
    let selected = computed(selected);
    let done = computed(done);
    let label = std::rc::Rc::new(label);
    let spoken = label.clone();
    let visible_label = label;
    let on_press = std::rc::Rc::new(on_press);
    #[cfg(target_os = "windows")]
    let keyboard_ref = {
        let reference = element_ref();
        let press = on_press.clone();
        super::button::activate_on_keys(reference, || true, move || press());
        reference
    };
    let press = on_press.clone();
    let row = base_button()
        .test_id(identity.id)
        .accessibility_label(move || Some(spoken()))
        .selected(move || selected.get())
        .w_full()
        .min_h(px(64.0))
        .p_3()
        .gap_3()
        .flex_row()
        .items_center()
        .rounded(scale::radius::container)
        .border_1()
        .border_color(move || {
            if selected.get() {
                palette(model).primary
            } else {
                palette(model).hairline
            }
        })
        .bg(move || {
            if selected.get() {
                palette(model).inset
            } else {
                super::tokens::canvas_panel(model)
            }
        })
        .hover(move |s| {
            s.bg(move || {
                mix(
                    super::tokens::canvas_panel(model),
                    palette(model).text,
                    super::tokens::wash::HOVER,
                )
            })
        })
        .active(move |s| s.bg(move || palette(model).inset))
        .focus_visible(move |s| {
            s.border_color(palette(model).primary)
                .ring(px(2.0))
                .ring_color(palette(model).primary.opacity(0.55))
        })
        .on_press(move || press())
        .child(
            view()
                .size(px(scale::disc::MD))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(scale::radius::PILL))
                .bg(move || {
                    if done.get() {
                        palette(model).success
                    } else {
                        palette(model).inset
                    }
                })
                .text_color(move || {
                    if done.get() {
                        palette(model).panel
                    } else {
                        palette(model).muted
                    }
                })
                .child(dynamic(move || {
                    if done.get() {
                        let pop = motion::pop();
                        view()
                            .bind_motion(&pop)
                            .child(icon::glyph(super::icons::CHECK, scale::icon::SM))
                            .into_element()
                    } else {
                        text(number.to_string())
                            .tabular_nums()
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .font_weight(FontWeight::SEMIBOLD)
                            .into_element()
                    }
                })),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    text(move || visible_label())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(scale::text::sized(scale::text::BODY))
                        .text_color(move || palette(model).text),
                )
                .child(
                    text(detail)
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted)
                        .truncate(),
                ),
        );
    #[cfg(target_os = "windows")]
    let row = row.element_ref(&keyboard_ref);
    motion::feedback(row)
}

pub use shared_ui::nav::Slide;
pub fn nav_group_header(
    model: Signal<Model>,
    key: precept_ui_core::i18n::Msg,
) -> shared_ui::nav::NavGroupHeader<impl shared_ui::Palette> {
    shared_ui::nav::nav_group_header(move || super::tokens::surface_palette(model), "")
        .label_fn(move || model.with(|m| m.word(key)).into())
}
