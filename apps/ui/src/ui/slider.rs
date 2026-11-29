//! The app's slider: the semantic `nsh/base` slider (arrow keys, Home/End,
//! Page Up/Down, the slider role and its value) styled from tokens. A thin
//! track in `inset` with a `primary` range and a round thumb in `raised`.
//! It reports while dragging (`on_preview`) and once per finished change
//! (`on_commit`), so saving happens once, not on every frame.
use super::prelude::*;
use nsh_base::{SliderValue, slider as base_slider};
use std::rc::Rc;

/// A slider builder; create it with [`slider`].
pub struct Slider {
    model: Signal<Model>,
    label: Rc<dyn Fn() -> SharedString>,
    value: Rc<dyn Fn() -> f64>,
    range: (f64, f64, f64),
    disabled: Rc<dyn Fn() -> bool>,
    id: Option<&'static str>,
    on_preview: Rc<dyn Fn(f64)>,
    on_commit: Rc<dyn Fn(f64)>,
}

/// A slider over `min..=max` in `step`s; `label` names it for screen readers.
pub fn slider(
    model: Signal<Model>,
    label: impl Fn() -> SharedString + 'static,
    value: impl Fn() -> f64 + 'static,
    (min, max, step): (f64, f64, f64),
) -> Slider {
    Slider {
        model,
        label: Rc::new(label),
        value: Rc::new(value),
        range: (min, max, step),
        disabled: Rc::new(|| false),
        id: None,
        on_preview: Rc::new(|_| {}),
        on_commit: Rc::new(|_| {}),
    }
}

impl Slider {
    pub fn disabled(mut self, disabled: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Rc::new(disabled);
        self
    }
    /// A static automation id (never derived from the label).
    pub fn id(mut self, id: &'static str) -> Self {
        self.id = Some(id);
        self
    }
    /// Each value while dragging or stepping.
    pub fn on_preview(mut self, f: impl Fn(f64) + 'static) -> Self {
        self.on_preview = Rc::new(f);
        self
    }
    /// The value a finished change (release, key step) settles on.
    pub fn on_commit(mut self, f: impl Fn(f64) + 'static) -> Self {
        self.on_commit = Rc::new(f);
        self
    }
}

impl IntoElement for Slider {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let (min, max, step) = self.range;
        let (value, label, disabled) = (self.value, self.label, self.disabled);
        let (preview, commit) = (self.on_preview, self.on_commit);
        let slider = base_slider()
            .value(move || Some(SliderValue::Single(value())))
            .min(min)
            .max(max)
            .step(step)
            .disabled(move || disabled())
            .accessibility_label(move || Some(label()))
            .on_change(move |v: &SliderValue| preview(v.start()))
            .on_change_end(move |v: &SliderValue| commit(v.start()))
            .w_full()
            .disabled_style(|s| s.opacity(0.45))
            .track_style(|s| s.w_full().h(px(scale::control::SM)).justify_center())
            .indicator_style(move |s| {
                s.w_full()
                    .h(px(4.0))
                    .rounded(px(scale::radius::PILL))
                    .bg(move || palette(model).inset)
                    .border_1()
                    .border_color(move || palette(model).border)
            })
            .range_style(move |s| {
                s.h_full()
                    .rounded(px(scale::radius::PILL))
                    .bg(move || palette(model).primary)
            })
            .thumb_style(move |s| {
                s.size(px(16.0))
                    .rounded(px(scale::radius::PILL))
                    .bg(move || palette(model).raised)
                    .border_2()
                    .border_color(move || palette(model).primary)
                    .shadow_sm()
                    // The ring's color here; its width only with the
                    // keyboard focus (the class below).
                    .ring_color(move || palette(model).primary.opacity(0.55))
            })
            .thumb_class("focus-visible:ring-2");
        match self.id {
            Some(id) => slider.test_id(id).into_element(),
            None => slider.into_element(),
        }
    }
}
