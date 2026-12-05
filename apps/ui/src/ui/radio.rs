//! The app's `RadioGroup`: one choice from a small visible set (a WSL
//! distribution, a connection target). Built on the semantic `nsh/base` radio
//! group: one Tab stop, arrows move and check, Space checks, the radio role and
//! checked state for screen readers. Each option is a full-width row with the
//! app's indicator, hover wash, pressed wash and a persistent checked fill.
use super::prelude::*;
use nsh_base::{radio as base_radio, radio_group as base_radio_group};
use std::rc::Rc;

type LabelFn = Rc<dyn Fn() -> SharedString>;
type StateFn = Rc<dyn Fn() -> bool>;
type PressFn = Rc<dyn Fn()>;

/// A radio group builder; create it with [`radio_group`] and add options in
/// reading order.
pub struct RadioGroup {
    model: Signal<Model>,
    label: LabelFn,
    options: Vec<AnyElement>,
    listed: bool,
}

/// An empty group; `label` is what screen readers call the set.
pub fn radio_group(model: Signal<Model>, label: impl Fn() -> SharedString + 'static) -> RadioGroup {
    RadioGroup {
        model,
        label: Rc::new(label),
        options: Vec::new(),
        listed: false,
    }
}

impl RadioGroup {
    /// Draw the options as hairline-divided rows in one list surface.
    pub fn listed(mut self) -> Self {
        self.listed = true;
        self
    }

    /// Add an option: its label, whether it is the chosen one, and what
    /// choosing it does. The app owns the value; choosing never unchecks.
    pub fn option(
        self,
        label: impl Into<SharedString>,
        checked: impl Fn() -> bool + 'static,
        on_select: impl Fn() + 'static,
    ) -> Self {
        let label: SharedString = label.into();
        self.option_fn(move || label.clone(), checked, on_select)
    }

    /// An option with a stable automation id.
    pub fn option_fn_id(
        self,
        id: &'static str,
        label: impl Fn() -> SharedString + 'static,
        checked: impl Fn() -> bool + 'static,
        on_select: impl Fn() + 'static,
    ) -> Self {
        self.option_inner(Some(id), label, None, checked, on_select)
    }

    /// An option with a stable automation id and a muted trailing detail caption.
    pub fn option_fn_id_detail(
        self,
        id: &'static str,
        label: impl Fn() -> SharedString + 'static,
        detail: impl Fn() -> SharedString + 'static,
        checked: impl Fn() -> bool + 'static,
        on_select: impl Fn() + 'static,
    ) -> Self {
        self.option_inner(Some(id), label, Some(Rc::new(detail)), checked, on_select)
    }

    /// An option whose localized label follows the current model.
    pub fn option_fn(
        self,
        label: impl Fn() -> SharedString + 'static,
        checked: impl Fn() -> bool + 'static,
        on_select: impl Fn() + 'static,
    ) -> Self {
        self.option_inner(None, label, None, checked, on_select)
    }

    fn option_inner(
        mut self,
        id: Option<&'static str>,
        label: impl Fn() -> SharedString + 'static,
        detail: Option<LabelFn>,
        checked: impl Fn() -> bool + 'static,
        on_select: impl Fn() + 'static,
    ) -> Self {
        let model = self.model;
        let label: LabelFn = Rc::new(label);
        let checked: StateFn = Rc::new(checked);
        let on_select: PressFn = Rc::new(on_select);
        let (c_row, c_dot, c_text, c_weight, c_a11y) = (
            checked.clone(),
            checked.clone(),
            checked.clone(),
            checked.clone(),
            label.clone(),
        );
        let listed = self.listed;
        let row = base_radio()
            .checked(move || checked())
            .accessibility_label(move || Some(c_a11y()))
            .on_change(move |_: &bool| on_select())
            .w_full()
            .flex_row()
            .items_center()
            .gap_3()
            .min_h(px(scale::control::MD))
            .bg(move || {
                if c_row() && !listed {
                    palette(model).inset
                } else {
                    palette(model).panel.opacity(0.0)
                }
            })
            .hover(move |s| s.bg(move || mix(palette(model).inset, palette(model).text, 0.07)))
            .active(move |s| s.bg(move || mix(palette(model).inset, palette(model).text, 0.13)));
        let row = if let Some(id) = id {
            row.test_id(id)
        } else {
            row
        };
        let row = if listed {
            row.px_4().py_3().focus_visible(move |s| {
                s.ring(px(2.0))
                    .ring_color(move || palette(model).primary.opacity(0.55))
            })
        } else {
            row.px_2()
                .py_1()
                .rounded(px(scale::radius::CONTROL))
                .border_2()
                .border_color(move || palette(model).panel.opacity(0.0))
                .focus(move |s| s.border_color(move || palette(model).primary))
        };
        let label_el = text(move || label())
            .text_size(scale::text::sized(scale::text::BODY))
            .style_when(move || c_weight(), |s| s.font_weight(FontWeight::MEDIUM))
            .text_color(move || {
                if c_text() || listed {
                    palette(model).text
                } else {
                    palette(model).muted
                }
            });
        let row = row
            .child(indicator(model, c_dot))
            .child(if detail.is_some() {
                label_el.flex_1().min_w_0().truncate()
            } else {
                label_el
            });
        let row = if let Some(detail) = detail {
            row.child(
                text(move || detail())
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted)
                    .flex_shrink_0(),
            )
        } else {
            row
        };
        self.options.push(motion::feedback(row).into_element());
        self
    }
}

/// The app's radio dot: a ring that fills with the accent when checked.
fn indicator(model: Signal<Model>, checked: StateFn) -> impl IntoElement {
    let ring = checked.clone();
    view()
        .size(px(scale::icon::SM))
        .items_center()
        .justify_center()
        .rounded(px(scale::radius::PILL))
        .border_2()
        .border_color(move || {
            if ring() {
                palette(model).primary
            } else {
                palette(model).border
            }
        })
        .child(
            view()
                .size(px(scale::icon::SM / 2.0 - 1.0))
                .rounded(px(scale::radius::PILL))
                .bg(move || palette(model).primary)
                .style_when(move || !checked(), |s| s.hidden()),
        )
}

impl IntoElement for RadioGroup {
    fn into_element(self) -> AnyElement {
        let label = self.label;
        let model = self.model;
        let listed = self.listed;
        let options = self.options.into_iter().enumerate().map(|(index, option)| {
            if !listed || index == 0 {
                option
            } else {
                view()
                    .border_t_1()
                    .border_color(move || palette(model).hairline)
                    .child(option)
                    .into_element()
            }
        });
        let group = base_radio_group()
            .accessibility_label(move || Some(label()))
            .gap_0()
            .children(options);
        if self.listed {
            group
                .overflow_hidden()
                .rounded(px(scale::radius::CONTAINER))
                .border_1()
                .border_color(move || palette(model).hairline)
                .bg(move || super::tokens::canvas_panel(model))
                .into_element()
        } else {
            group.gap_0p5().into_element()
        }
    }
}
