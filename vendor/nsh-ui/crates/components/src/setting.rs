//! Settings with a separately focusable control. Give the control its own accessible name.
use crate::{Palette, chrome};
use nsh_core::{element::View, prelude::*};

pub struct SettingRow<P> {
    palette: P,
    labels: View,
    control: AnyElement,
    divided: bool,
    indented: bool,
}

pub fn setting_row<P: Palette>(
    palette: P,
    label: impl IntoReactive<SharedString>,
    control: impl IntoElement,
) -> SettingRow<P> {
    SettingRow {
        palette,
        labels: view().flex_1().min_w_0().gap_1().items_start().child(
            text(label)
                .text_size(crate::scaled_text(14.))
                .text_color(move || palette().text),
        ),
        control: control.into_element(),
        divided: false,
        indented: false,
    }
}

impl<P: Palette> SettingRow<P> {
    pub fn help(mut self, caption: impl IntoReactive<SharedString>) -> Self {
        let p = self.palette;
        self.labels = self.labels.child(
            text(caption)
                .text_size(crate::scaled_text(12.))
                .text_color(move || p().muted),
        );
        self
    }
    pub fn extra(mut self, extra: impl IntoElement) -> Self {
        self.labels = self.labels.child(extra);
        self
    }
    pub fn divided(mut self, value: bool) -> Self {
        self.divided = value;
        self
    }
    pub fn indented(mut self, value: bool) -> Self {
        self.indented = value;
        self
    }
}
impl<P: Palette> IntoElement for SettingRow<P> {
    fn into_element(self) -> AnyElement {
        let p = self.palette;
        let mut row = view().flex_row().gap_3().items_center().px_4().py_3();
        if self.divided {
            row = row.border_t_1().border_color(move || p().hairline);
        }
        if self.indented {
            row = row.pl_6().child(chrome::hairline_v(p));
        }
        row.child(self.labels)
            .child(view().flex_shrink_0().child(self.control))
            .into_element()
    }
}
