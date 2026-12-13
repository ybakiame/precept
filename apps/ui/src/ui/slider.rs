//! The app's slider: the semantic `nsh/base` slider (arrow keys, Home/End,
//! Page Up/Down, the slider role and its value) styled from tokens. A thin
//! track in `inset` with a `primary` range and a round thumb in `raised`.
//! It reports while dragging (`on_preview`) and once per finished change
//! (`on_commit`), so saving happens once, not on every frame.
use super::prelude::*;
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
        let slider = shared_ui::slider(
            self.range,
            move || (self.value)(),
            move || (self.disabled)(),
            move || (self.label)(),
            move |v| (self.on_preview)(v),
            move |v| (self.on_commit)(v),
            shared_ui::SliderStyle {
                colors: move || {
                    let p = palette(model);
                    shared_ui::SliderColors {
                        track: p.inset,
                        border: p.border,
                        primary: p.primary,
                        thumb: p.raised,
                    }
                },
                thickness: 4.0,
                duration: || 0.0,
            },
        )
        .disabled_style(|s| s.opacity(0.45));
        match self.id {
            Some(id) => slider.test_id(id).into_element(),
            None => slider.into_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;

    #[component]
    fn SliderExample() -> impl IntoElement {
        let model = signal(Model::loading());
        let value = signal(80.0);
        let commits = signal(Vec::<f64>::new());
        view()
            .child(
                slider(
                    model,
                    || "Opacity".into(),
                    move || value.get(),
                    (50.0, 100.0, 1.0),
                )
                .id("slider.opacity")
                .on_preview(move |v| value.set(v))
                .on_commit(move |v| commits.update(|items| items.push(v))),
            )
            .child(text(move || format!("{} {:?}", value.get(), commits.get())))
    }

    #[test]
    fn slider_keys_preview_and_commit_once_per_change() {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<SliderExample>());
        config.environment.os = nsh_core::platform::Os::Windows;
        config.environment.idiom = nsh_core::platform::Idiom::Desktop;
        let mut app = nsh_testing::Headless::start(config).unwrap();
        app.wait_for("id:slider.opacity").unwrap();
        app.press_key("tab").unwrap();
        app.press_key("home").unwrap();
        app.wait_for("50 [50.0]").unwrap();
        app.press_key("right").unwrap();
        app.wait_for("51 [50.0, 51.0]").unwrap();
    }
}
