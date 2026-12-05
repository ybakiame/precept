//! Page sections: a muted 13/600 heading with an optional trailing ghost action
//! (or control), 8pt gap, then the section's content. Replaces card titles for
//! page sections.
use super::prelude::*;
use super::{ButtonSize, ButtonVariant, button};
use std::rc::Rc;

/// A page section builder; create it with [`section`] or [`section_fn`].
pub struct Section {
    model: Signal<Model>,
    title: Rc<dyn Fn() -> SharedString>,
    trailing: Option<AnyElement>,
    children: Vec<AnyElement>,
}

/// A section with a static heading.
pub fn section(model: Signal<Model>, title: impl Into<SharedString>) -> Section {
    let title = title.into();
    section_fn(model, move || title.clone())
}

/// A section with a reactive heading.
pub fn section_fn(model: Signal<Model>, title: impl Fn() -> SharedString + 'static) -> Section {
    Section {
        model,
        title: Rc::new(title),
        trailing: None,
        children: Vec::new(),
    }
}

impl Section {
    /// A quiet trailing ghost action beside the heading (e.g. "Open Rules").
    pub fn action(self, label: impl Into<SharedString>, on_press: impl Fn() + 'static) -> Self {
        let label = label.into();
        self.action_fn(move || label.clone(), on_press)
    }
    /// A quiet trailing ghost action with a reactive label.
    pub fn action_fn(
        mut self,
        label: impl Fn() -> SharedString + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let model = self.model;
        self.trailing = Some(
            button(model, "")
                .label_fn(label)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Small)
                .on_press(on_press)
                .into_element(),
        );
        self
    }
    /// A quiet trailing ghost action with a stable automation id.
    pub fn action_id(
        mut self,
        id: &'static str,
        label: impl Fn() -> SharedString + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let model = self.model;
        self.trailing = Some(
            button(model, "")
                .test_id(id)
                .label_fn(label)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Small)
                .on_press(on_press)
                .into_element(),
        );
        self
    }
    /// A custom trailing element beside the heading (a caption, control group,
    /// or non-ghost action).
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_element());
        self
    }
    /// Append content below the heading.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_element());
        self
    }
}

impl IntoElement for Section {
    fn into_element(self) -> AnyElement {
        let model = self.model;
        let title = self.title;
        let mut header = view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                text(move || title())
                    .role(AccessibilityRole::Header)
                    .text_size(scale::text::sized(scale::text::SECTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || palette(model).muted),
            );
        if let Some(trailing) = self.trailing {
            header = header.child(trailing);
        }
        view()
            .flex_shrink_0()
            .gap_2()
            .child(header)
            .children(self.children)
            .into_element()
    }
}
