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
    indented: bool,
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
        indented: false,
    }
}

impl SettingRow {
    pub fn indented(mut self, indented: bool) -> Self {
        self.indented = indented;
        self
    }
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
        let mut row = shared_ui::setting::setting_row(
            move || super::tokens::surface_palette(model),
            move || label(),
            self.control,
        )
        .divided(self.divided)
        .indented(self.indented);
        if let Some(help) = self.help {
            row = row.help(move || help());
        }
        if let Some(extra) = self.extra {
            row = row.extra(extra);
        }
        row.into_element()
    }
}
