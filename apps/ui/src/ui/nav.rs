//! The app's `NavItem`: one sidebar destination. A ghost button that fills
//! the sidebar's width, with its icon in a fixed lane and one persistent
//! selected fill (never a leading bar). Keyboard, focus ring and press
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
        let shown = if n > 99 {
            "99+".to_owned()
        } else {
            n.to_string()
        };
        let pop = motion::pop();
        view()
            .min_w(px(scale::icon::LG))
            .px_1p5()
            .items_center()
            .rounded(px(scale::radius::PILL))
            .bg(move || palette(model).primary)
            .bind_motion(&pop)
            .child(
                text(shown)
                    .tabular_nums()
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || palette(model).on_primary),
            )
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
        .rounded(px(scale::radius::CONTAINER))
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

/// One selection for a column of rows in several groups (the sidebar): the
/// rows register as they are built, and one indicator behind them slides to
/// the current row (`base`, ease-in-out; it jumps under reduced motion and
/// on its first placement). The rows draw no selected fill of their own
/// meanwhile ([`super::button::Button::quiet_selection`]). In the compact,
/// wrapped layout it hides and the rows draw their own fills.
#[derive(Clone)]
pub struct Slide<K: Copy + PartialEq + 'static> {
    rows: std::rc::Rc<std::cell::RefCell<Vec<(K, ElementRef)>>>,
    /// Bumped whenever a row or a group moves, to measure again.
    moved: Signal<u32>,
}

impl<K: Copy + PartialEq + 'static> Default for Slide<K> {
    fn default() -> Self {
        Self {
            rows: Default::default(),
            moved: signal(0),
        }
    }
}

impl<K: Copy + PartialEq + 'static> Slide<K> {
    /// `child` as the row for `key`.
    pub fn row(&self, key: K, child: impl IntoElement) -> AnyElement {
        let reference = element_ref();
        self.rows.borrow_mut().push((key, reference));
        let moved = self.moved;
        view()
            .element_ref(&reference)
            .on_layout(move |_: &Bounds<Points>| {
                if !compact() {
                    moved.update(|m| *m = m.wrapping_add(1));
                }
            })
            .child(child)
            .into_element()
    }

    /// `child` as a group of rows: when it moves (a group above it grew),
    /// the indicator measures again.
    pub fn group(&self, child: impl IntoElement) -> AnyElement {
        let moved = self.moved;
        view()
            .on_layout(move |_: &Bounds<Points>| {
                if !compact() {
                    moved.update(|m| *m = m.wrapping_add(1));
                }
            })
            .child(child)
            .into_element()
    }

    /// Trigger a fresh measurement when layout geometry changes without an
    /// `on_layout` resize on the row itself (such as expanding a collapsible group).
    pub fn invalidate(&self) {
        self.moved.update(|m| *m = m.wrapping_add(1));
    }

    /// The indicator, the first child of `container` (whose ref it is),
    /// placed under the row `current` names. Build it after the rows.
    pub fn indicator(
        &self,
        model: Signal<Model>,
        container: ElementRef,
        current: impl Fn() -> K + 'static,
    ) -> AnyElement {
        let rows = self.rows.clone();
        let y = animated_value(0.0);
        let (x, w, h) = (signal(0.0_f32), signal(0.0_f32), signal(0.0_f32));
        let shown = signal(false);
        let placed = stored(std::cell::Cell::new(false));
        let last_target = stored(std::cell::Cell::new(None::<(K, f32)>));
        let generation = signal(0_u64);
        // Bumped to measure again once layout has happened.
        let retry = signal(0_u8);
        let moved = self.moved;
        let current = computed(current);
        effect(move || {
            let key = current.get();
            let attempt = retry.get();
            let _ = moved.get();
            let _ = window();
            if compact() {
                shown.set(false);
                return;
            }
            let run = generation.get_untracked().wrapping_add(1);
            generation.set(run);
            let Some(row) = rows
                .borrow()
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, r)| *r)
            else {
                shown.set(false);
                return;
            };
            spawn(async move {
                let (Some(at), Some(frame)) = (row.measure().await, container.measure().await)
                else {
                    if attempt < 8 {
                        request_animation_frame(move |_| retry.update(|r| *r += 1));
                    }
                    return;
                };
                if at.frame.size.height.0 <= 0.0 || at.frame.size.width.0 <= 0.0 {
                    if attempt < 8 {
                        request_animation_frame(move |_| retry.update(|r| *r += 1));
                    }
                    shown.set(false);
                    return;
                }
                if generation.get_untracked() != run {
                    return;
                }
                // Only the newest layout measurement may move or restart the slide.
                let top = at.page.y.0 - frame.page.y.0;
                x.set(at.page.x.0 - frame.page.x.0);
                w.set(at.frame.size.width.0);
                h.set(at.frame.size.height.0);
                let same_target = last_target.with(|last| last.get() == Some((key, top)));
                if !placed.with(|p| p.get()) || reduce_motion() {
                    y.set(top);
                    placed.with(|p| p.set(true));
                } else if same_target {
                    y.set(top);
                } else {
                    y.timing(top, motion::BASE, Easing::EaseInOut);
                }
                last_target.with(|last| last.set(Some((key, top))));
                shown.set(true);
            });
        });
        view()
            .absolute()
            .top_0()
            .left(move || px(x.get()))
            .w(move || px(w.get()))
            .h(move || px(h.get()))
            .bind_translate_y(&y)
            .rounded(px(scale::radius::CONTROL))
            .bg(move || palette(model).inset)
            .style_when(move || !shown.get(), |s| s.hidden())
            .pointer_events(PointerEvents::None)
            .accessibility_elements_hidden(true)
            .into_element()
    }
}
