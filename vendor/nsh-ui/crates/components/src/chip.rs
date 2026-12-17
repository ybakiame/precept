//! Compact filters and add actions.
use crate::{Palette, feedback, icon::glyph};
use nsh_base::ButtonElement;
use nsh_core::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipVariant {
    Filter,
    Add,
}

pub struct Chip<P> {
    palette: P,
    button: ButtonElement,
    variant: ChipVariant,
    label: Box<dyn Fn() -> SharedString>,
    spoken: Option<Box<dyn Fn() -> SharedString>>,
    selected: Box<dyn Fn() -> bool>,
    icon: Option<AnyElement>,
}

pub fn chip<P: Palette>(
    palette: P,
    label: impl Into<SharedString>,
    control_radius: impl Fn() -> Length + 'static,
) -> Chip<P> {
    let label = label.into();
    Chip {
        palette,
        button: feedback(palette).rounded(control_radius),
        variant: ChipVariant::Filter,
        label: Box::new(move || label.clone()),
        spoken: None,
        selected: Box::new(|| false),
        icon: None,
    }
}
impl<P> Chip<P> {
    pub fn variant(mut self, value: ChipVariant) -> Self {
        self.variant = value;
        self
    }
    pub fn label_fn(mut self, label: impl Fn() -> SharedString + 'static) -> Self {
        self.label = Box::new(label);
        self
    }
    pub fn selected(mut self, value: impl Fn() -> bool + 'static) -> Self {
        self.selected = Box::new(value);
        self
    }
    pub fn trailing_icon(mut self, path: &str) -> Self {
        self.icon = Some(glyph(path, 14.));
        self
    }
    pub fn spoken(mut self, name: impl Fn() -> SharedString + 'static) -> Self {
        self.spoken = Some(Box::new(name));
        self
    }
    pub fn test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.button = self.button.test_id(&id.into());
        self
    }
    pub fn expanded(mut self, value: impl Fn() -> Option<bool> + 'static) -> Self {
        self.button = self.button.expanded(value);
        self
    }
    pub fn focus_ref(mut self, reference: ElementRef) -> Self {
        self.button = self.button.element_ref(&reference);
        self
    }
    pub fn on_press(mut self, press: impl Fn() + 'static) -> Self {
        self.button = self.button.on_press(press);
        self
    }
}
impl<P: Palette> IntoElement for Chip<P> {
    fn into_element(self) -> AnyElement {
        let p = self.palette;
        let label = computed(self.label);
        let selected = computed(self.selected);
        let filter = self.variant == ChipVariant::Filter;
        let button = if filter {
            self.button.rounded_full()
        } else {
            self.button
        };
        button
            .flex_row()
            .items_center()
            .justify_center()
            .gap_1p5()
            .px_2p5()
            .py_0p5()
            .min_h(px(26.))
            .accessibility_label(move || {
                Some(self.spoken.as_ref().map_or_else(|| label.get(), |f| f()))
            })
            .selected(move || selected.get())
            .bg(move || {
                let p = p();
                if selected.get() {
                    p.tinted(p.primary)
                } else if filter {
                    p.panel.opacity(0.)
                } else {
                    p.panel
                }
            })
            .border_1()
            .border_color(move || {
                if selected.get() {
                    p().primary
                } else {
                    p().hairline
                }
            })
            .text_color(move || {
                if filter && !selected.get() {
                    p().muted
                } else {
                    p().text
                }
            })
            .child(text(move || label.get()).text_size(crate::scaled_text(12.)))
            .children(self.icon)
            .into_element()
    }
}
