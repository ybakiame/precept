//! Inline contextual messages. The icon is decorative.
use crate::{Palette, icon::glyph};
use nsh_core::{element::View, prelude::*};

/// Callouts and badges share the same semantic roles.
pub use crate::status::BadgeTone as CalloutTone;

pub struct Callout<P> {
    palette: P,
    body: View,
    title: AnyElement,
    tone: CalloutTone,
    icon: Option<AnyElement>,
    description: Option<AnyElement>,
    trailing: Option<AnyElement>,
}

pub fn callout<P: Palette>(
    palette: P,
    title: impl IntoReactive<SharedString>,
    radius: impl Fn() -> Length + 'static,
) -> Callout<P> {
    Callout {
        palette,
        body: view()
            .rounded(radius)
            .flex_row()
            .items_center()
            .gap_3()
            .px_3()
            .py_2(),
        title: text(title)
            .text_size(crate::scaled_text(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .into_element(),
        tone: CalloutTone::Neutral,
        icon: None,
        description: None,
        trailing: None,
    }
}

impl<P: Palette> Callout<P> {
    pub fn tone(mut self, tone: CalloutTone) -> Self {
        self.tone = tone;
        self
    }
    pub fn icon(mut self, path: &str) -> Self {
        self.icon = Some(glyph(path, 16.));
        self
    }
    pub fn description(mut self, description: impl IntoReactive<SharedString>) -> Self {
        let p = self.palette;
        self.description = Some(
            text(description)
                .text_size(crate::scaled_text(12.))
                .text_color(move || p().muted)
                .into_element(),
        );
        self
    }
    pub fn trailing(mut self, end: impl IntoElement) -> Self {
        self.trailing = Some(end.into_element());
        self
    }
    pub fn test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.body = self.body.test_id(&id.into());
        self
    }
}
impl<P: Palette> IntoElement for Callout<P> {
    fn into_element(self) -> AnyElement {
        let p = self.palette;
        let tone = self.tone;
        let ink = move || tone.colors(p()).1;
        self.body
            .bg(move || tone.colors(p()).0)
            .border_1()
            .border_color(move || ink().opacity(0.22))
            .children(self.icon.map(|i| view().text_color(ink).child(i)))
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .text_color(ink)
                    .child(self.title)
                    .children(self.description),
            )
            .children(self.trailing.map(|end| view().flex_shrink_0().child(end)))
            .into_element()
    }
}
