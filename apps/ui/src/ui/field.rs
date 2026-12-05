//! The app's `Field`: a visible label, its control and optional help, stacked
//! with the spacing of one control's parts. The label stays next to the control
//! it names; help and validation sit directly under it, never elsewhere.
use super::prelude::*;
use std::rc::Rc;

type TextFn = Rc<dyn Fn() -> SharedString>;

/// A field builder; create it with [`field`].
pub struct Field {
    model: Signal<Model>,
    label: TextFn,
    control: AnyElement,
    help: Option<TextFn>,
}

/// A labeled control (usually a `ui::input`).
pub fn field(
    model: Signal<Model>,
    label: impl Fn() -> SharedString + 'static,
    control: impl IntoElement,
) -> Field {
    Field {
        model,
        label: Rc::new(label),
        control: control.into_element(),
        help: None,
    }
}

impl Field {
    /// A short sentence under the control: what it expects or how to recover.
    pub fn help(mut self, help: impl Fn() -> SharedString + 'static) -> Self {
        self.help = Some(Rc::new(help));
        self
    }
}

impl IntoElement for Field {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let label = self.label;
        let mut body = view()
            .gap_1()
            .child(
                text(move || label())
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || palette(model).text),
            )
            .child(self.control);
        if let Some(help) = self.help {
            body = body.child(
                text(move || help())
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            );
        }
        body.into_element()
    }
}

/// A horizontal setting row: label + optional help on the left, aligned
/// control on the right, with an optional top hairline divider.
pub struct SettingRow {
    model: Signal<Model>,
    label: TextFn,
    control: AnyElement,
    help: Option<TextFn>,
    extra: Option<AnyElement>,
    divided: bool,
}

/// A horizontal setting row for Settings and Diagnostics panels.
pub fn setting_row(
    model: Signal<Model>,
    label: impl Fn() -> SharedString + 'static,
    control: impl IntoElement,
) -> SettingRow {
    SettingRow {
        model,
        label: Rc::new(label),
        control: control.into_element(),
        help: None,
        extra: None,
        divided: false,
    }
}

impl SettingRow {
    /// A short caption directly under the setting label.
    pub fn help(mut self, help: impl Fn() -> SharedString + 'static) -> Self {
        self.help = Some(Rc::new(help));
        self
    }

    /// Secondary status or metadata shown beneath the setting description.
    pub fn extra(mut self, extra: impl IntoElement) -> Self {
        self.extra = Some(extra.into_element());
        self
    }

    /// Adds a top hairline divider above this row.
    pub fn divided(mut self, divided: bool) -> Self {
        self.divided = divided;
        self
    }
}

impl IntoElement for SettingRow {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let label = self.label;
        let divided = self.divided;
        // A definite-width text column: the label and help wrap inside it
        // instead of being measured at one width and drawn at another.
        let mut left = view().flex_1().min_w_0().gap_0p5().child(
            text(move || label())
                .w_full()
                .text_size(scale::text::sized(scale::text::BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || palette(model).text),
        );
        if let Some(help) = self.help {
            // Help that is empty right now takes no space.
            left = left.child(dynamic(move || {
                let words = help();
                if words.is_empty() {
                    return crate::ui::nothing();
                }
                text(words)
                    .w_full()
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted)
                    .into_element()
            }));
        }
        if let Some(extra) = self.extra {
            left = left.child(extra);
        }
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_4()
            .py_3()
            .style_when(move || divided, |s| s.border_t_1())
            .border_color(move || palette(model).hairline)
            .child(left)
            .child(view().flex_shrink_0().child(self.control))
            .into_element()
    }
}
