//! Bounded lists and page sections. Use the native virtual list for large collections.
use crate::{Palette, chrome, feedback};
use nsh_core::{element::View, prelude::*};

pub fn panel_surface(
    p: impl Palette,
    radius: impl Fn() -> Length + 'static,
    fill: impl Fn() -> AdaptiveColor + 'static,
) -> View {
    view()
        .overflow_hidden()
        .border_1()
        .border_color(move || p().hairline)
        .rounded(radius)
        .bg(fill)
}

pub fn list_surface(p: impl Palette, radius: impl Fn() -> Length + 'static) -> View {
    panel_surface(p, radius, move || p().panel)
}

pub struct List<P> {
    palette: P,
    body: View,
    empty: bool,
}

/// Stack bounded rows with one divider between neighbors.
///
/// ```no_run
/// use nsh_core::prelude::*;
/// use nsh_ui_components::{Palette, list::{list, section}, setting::setting_row, switch::switch};
///
/// fn preferences(p: impl Palette) -> AnyElement {
///     let enabled = signal(false);
///     let label = || "Show labels".into();
///     let control = switch(p, label, move || enabled.get(), || false,
///         move |next| enabled.set(next)).test_id("show-labels");
///     section(p, "Display")
///         .child(list(p, || px(8.).into()).row(setting_row(p, label, control)))
///         .into_element()
/// }
/// ```
pub fn list<P: Palette>(palette: P, radius: impl Fn() -> Length + 'static) -> List<P> {
    List {
        palette,
        body: list_surface(palette, radius),
        empty: true,
    }
}

impl<P: Palette> List<P> {
    pub fn fill(mut self, fill: impl Fn() -> AdaptiveColor + 'static) -> Self {
        self.body = self.body.bg(fill);
        self
    }
    pub fn test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.body = self.body.test_id(&id.into());
        self
    }
    pub fn row(mut self, row: impl IntoElement) -> Self {
        if !self.empty {
            self.body = self.body.child(chrome::hairline_h(self.palette));
        }
        self.empty = false;
        self.body = self.body.child(row);
        self
    }
    pub fn group_header(self, label: impl IntoReactive<SharedString>) -> Self {
        let p = self.palette;
        self.row(list_group_header(p, label, None))
    }
}
impl<P> IntoElement for List<P> {
    fn into_element(self) -> AnyElement {
        self.body.into_element()
    }
}

pub fn list_group_header(
    p: impl Palette,
    label: impl IntoReactive<SharedString>,
    trailing: Option<AnyElement>,
) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_4()
        .py_2()
        .bg(move || p().inset.opacity(0.45))
        .child(
            text(label)
                .flex_1()
                .min_w_0()
                .role(AccessibilityRole::Header)
                .text_size(crate::scaled_text(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || p().muted),
        )
        .children(trailing)
        .into_element()
}

#[derive(Default)]
struct RowOptions {
    compact: bool,
    start: bool,
    warning: bool,
    selected: Option<Box<dyn Fn() -> bool>>,
    press: Option<Box<dyn Fn()>>,
    spoken: Option<Box<dyn Fn() -> SharedString>>,
    id: Option<SharedString>,
    children: Vec<AnyElement>,
    trailing: Option<AnyElement>,
}

pub struct ListRow<P> {
    palette: P,
    options: RowOptions,
}

pub fn list_row<P: Palette>(palette: P) -> ListRow<P> {
    ListRow {
        palette,
        options: RowOptions::default(),
    }
}
impl<P> ListRow<P> {
    pub fn compact(mut self) -> Self {
        self.options.compact = true;
        self
    }
    pub fn align_start(mut self) -> Self {
        self.options.start = true;
        self
    }
    pub fn warning_tint(mut self) -> Self {
        self.options.warning = true;
        self
    }
    pub fn selected(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.options.selected = Some(Box::new(f));
        self
    }
    /// Keep other interactive controls outside an actionable row.
    pub fn on_press(mut self, f: impl Fn() + 'static) -> Self {
        self.options.press = Some(Box::new(f));
        self
    }
    pub fn spoken(mut self, f: impl Fn() -> SharedString + 'static) -> Self {
        self.options.spoken = Some(Box::new(f));
        self
    }
    pub fn test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.options.id = Some(id.into());
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.options.children.push(child.into_element());
        self
    }
    pub fn trailing(mut self, child: impl IntoElement) -> Self {
        self.options.trailing = Some(child.into_element());
        self
    }
}

impl<P: Palette> IntoElement for ListRow<P> {
    fn into_element(self) -> AnyElement {
        let p = self.palette;
        let RowOptions {
            compact,
            start,
            warning,
            selected,
            press,
            spoken,
            id,
            children,
            trailing,
        } = self.options;
        let selected = computed(move || selected.as_ref().is_some_and(|f| f()));
        let fill = move || {
            let p = p();
            if selected.get() {
                p.inset
            } else if warning {
                p.warning.opacity(0.06)
            } else {
                p.panel.opacity(0.)
            }
        };
        let mut content = view()
            .w_full()
            .min_w_0()
            .flex_row()
            .gap_3()
            .px_4()
            .py(px(if compact { 8. } else { 12. }));
        content = if start {
            content.items_start()
        } else {
            content.items_center()
        };
        content = content.children(children);
        if let Some(end) = trailing {
            content = content.child(view().ml(Length::Auto).flex_shrink_0().child(end));
        }
        if let Some(press) = press {
            let mut row = feedback(p)
                .w_full()
                .bg(fill)
                .selected(move || selected.get())
                .on_press(press);
            if let Some(name) = spoken {
                row = row.accessibility_label(move || Some(name()));
            }
            if let Some(id) = id {
                row = row.test_id(&id);
            }
            row.child(content).into_element()
        } else {
            if let Some(id) = id {
                content = content.test_id(&id);
            }
            if let Some(name) = spoken {
                content = content.label(name);
            }
            content.bg(fill).into_element()
        }
    }
}

pub struct Section {
    heading: View,
    children: Vec<AnyElement>,
}
pub fn section(p: impl Palette, title: impl Into<SharedString>) -> Section {
    let title = title.into();
    section_fn(p, move || title.clone())
}
pub fn section_fn(p: impl Palette, title: impl Fn() -> SharedString + 'static) -> Section {
    Section {
        heading: view().flex_row().items_center().gap_3().child(
            text(title)
                .flex_1()
                .min_w_0()
                .role(AccessibilityRole::Header)
                .text_size(crate::scaled_text(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || p().muted),
        ),
        children: vec![],
    }
}
impl Section {
    pub fn trailing(mut self, end: impl IntoElement) -> Self {
        self.heading = self.heading.child(end);
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_element());
        self
    }
}
impl IntoElement for Section {
    fn into_element(self) -> AnyElement {
        view()
            .flex_shrink_0()
            .gap_2()
            .child(self.heading)
            .children(self.children)
            .into_element()
    }
}
