//! The app's `Properties`: read-only facts as label / value rows on two fixed
//! lanes, so values line up down the region and a missing value never moves
//! the next row. Values are sanitized display text; long values wrap.
use super::prelude::*;
use precept_ui_core::presentation::sanitize;

/// A properties builder; create it with [`properties`].
pub struct Properties {
    model: Signal<Model>,
    rows: Vec<(SharedString, String)>,
}

/// An empty list.
pub fn properties(model: Signal<Model>) -> Properties {
    Properties {
        model,
        rows: Vec::new(),
    }
}

impl Properties {
    /// One fact: its label and its value (display text, sanitized here).
    pub fn row(mut self, label: impl Into<SharedString>, value: impl AsRef<str>) -> Self {
        self.rows
            .push((label.into(), sanitize(value.as_ref(), 512)));
        self
    }
}

impl IntoElement for Properties {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        view()
            .gap_2()
            .children(self.rows.into_iter().map(move |(label, value)| {
                // One element for assistive technology: "Label: value".
                let spoken = format!("{label}: {value}");
                view().accessible(true).label(spoken).child(property_row(
                    model,
                    label,
                    text(value)
                        .text_size(scale::text::sized(scale::text::BODY))
                        .text_color(move || palette(model).text),
                ))
            }))
            .into_element()
    }
}

/// A property row whose value is an interactive control or a display value.
pub(super) fn property_row(
    model: Signal<Model>,
    label: impl Into<SharedString>,
    value: impl IntoElement,
) -> AnyElement {
    view()
        .flex_row()
        .items_start()
        .gap_3()
        .style_when(compact, |s| s.flex_col().gap_0p5())
        .child(
            text(label.into())
                .w(px(scale::layout::LABEL_LANE))
                .flex_shrink_0()
                .text_size(scale::text::sized(scale::text::BODY))
                .text_color(move || palette(model).muted),
        )
        .child(view().flex_1().min_w_0().child(value))
        .into_element()
}

/// A compact one-line document property row: a fixed muted icon+label column
/// beside a wrapping value column.
pub(super) fn compact_property_row(
    model: Signal<Model>,
    icon_path: &'static str,
    label: impl Fn() -> SharedString + 'static,
    value: impl IntoElement,
) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_start()
        .gap_2()
        .style_when(compact, |s| s.flex_col().gap_0p5())
        .child(
            view()
                .w(px(scale::layout::PROPERTY_LABEL))
                .h(px(30.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .gap_2()
                .text_color(move || palette(model).muted)
                .child(icon::glyph(icon_path, scale::icon::SM))
                .child(
                    text(label)
                        .text_size(scale::text::sized(scale::text::SECTION))
                        .truncate(),
                ),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .min_h(px(30.0))
                .justify_center()
                .child(value),
        )
        .into_element()
}
