//! Guided launch steps: the launch guide's numbered step row.
use super::prelude::*;
use std::rc::Rc;

type StateFn = Rc<dyn Fn() -> bool>;
type PressFn = Rc<dyn Fn()>;

/// One numbered launch-guide step builder. The shared rail indicator may draw
/// selection behind it; otherwise the row draws its own selected fill.
pub struct GuideStep {
    model: Signal<Model>,
    number: u8,
    label: Rc<dyn Fn() -> SharedString>,
    description: Rc<dyn Fn() -> SharedString>,
    selected: StateFn,
    done: StateFn,
    disabled: StateFn,
    quiet_selection: StateFn,
    test_id: Option<&'static str>,
    on_press: PressFn,
}

/// A numbered guide step with its visible label and explanation.
pub fn guide_step(
    model: Signal<Model>,
    number: u8,
    label: impl Fn() -> SharedString + 'static,
    description: impl Fn() -> SharedString + 'static,
) -> GuideStep {
    GuideStep {
        model,
        number,
        label: Rc::new(label),
        description: Rc::new(description),
        selected: Rc::new(|| false),
        done: Rc::new(|| false),
        disabled: Rc::new(|| false),
        quiet_selection: Rc::new(|| false),
        test_id: None,
        on_press: Rc::new(|| {}),
    }
}

impl GuideStep {
    /// Whether this is the current step.
    pub fn selected(mut self, selected: impl Fn() -> bool + 'static) -> Self {
        self.selected = Rc::new(selected);
        self
    }
    /// Whether this step's required result has been observed.
    pub fn done(mut self, done: impl Fn() -> bool + 'static) -> Self {
        self.done = Rc::new(done);
        self
    }
    /// Whether prerequisites prevent entering this step.
    pub fn disabled(mut self, disabled: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Rc::new(disabled);
        self
    }
    /// Whether a shared indicator draws the selected fill instead of this row.
    pub fn quiet_selection(mut self, quiet: impl Fn() -> bool + 'static) -> Self {
        self.quiet_selection = Rc::new(quiet);
        self
    }
    /// Stable automation id for this step.
    pub fn test_id(mut self, id: &'static str) -> Self {
        self.test_id = Some(id);
        self
    }
    /// Enters this step.
    pub fn on_press(mut self, on_press: impl Fn() + 'static) -> Self {
        self.on_press = Rc::new(on_press);
        self
    }
}

impl IntoElement for GuideStep {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let number = self.number;
        let selected_fn = self.selected.clone();
        let done_fn = self.done.clone();
        let disabled_fn = self.disabled.clone();
        let quiet_fn = self.quiet_selection.clone();
        let selected = computed(move || selected_fn());
        let done = computed(move || done_fn());
        let disabled = computed(move || disabled_fn());
        let quiet = computed(move || quiet_fn());
        let accessibility_label = self.label.clone();
        let visible_label = self.label;
        let visible_description = self.description;
        let on_press = self.on_press;
        base_button()
            .test_id(self.test_id.unwrap_or("guide.step"))
            .accessibility_label(move || Some(accessibility_label()))
            .selected(move || selected.get())
            .disabled(move || disabled.get())
            .disabled_style(|s| s.opacity(0.45))
            .w_full()
            .min_h(px(64.0))
            .px_3()
            .py_2()
            .gap_3()
            .flex_row()
            .items_start()
            .rounded(px(scale::radius::CONTROL))
            .border_1()
            .border_color(move || palette(model).panel.opacity(0.0))
            .bg(move || {
                if selected.get() && !quiet.get() {
                    palette(model).inset
                } else {
                    palette(model).panel.opacity(0.0)
                }
            })
            .hover(move |s| s.bg(move || palette(model).text.opacity(super::tokens::wash::HOVER)))
            .active(move |s| s.bg(move || palette(model).inset))
            .focus_visible(move |s| {
                s.border_color(move || palette(model).primary)
                    .ring(px(2.0))
                    .ring_color(move || palette(model).primary.opacity(0.55))
            })
            .on_press(move || on_press())
            .child(
                view()
                    .size(px(scale::disc::MD))
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(px(scale::radius::PILL))
                    .border_1()
                    .border_color(move || {
                        if done.get() {
                            palette(model).success
                        } else {
                            palette(model).hairline
                        }
                    })
                    .bg(move || {
                        if done.get() {
                            palette(model).success.opacity(super::tokens::tint::REST)
                        } else {
                            palette(model).panel
                        }
                    })
                    .text_color(move || {
                        if done.get() {
                            palette(model).success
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
                        text(move || visible_description())
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    ),
            )
            .into_element()
    }
}
