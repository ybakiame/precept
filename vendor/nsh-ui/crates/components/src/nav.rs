//! Sidebar group headings, counts and a measured selection indicator.
use crate::{
    Palette, feedback,
    icon::{glyph, icons},
    motion,
    status::{StatusTone, status_dot},
};
use nsh_core::prelude::*;
use std::{cell::RefCell, rc::Rc};

fn count_label(n: usize) -> SharedString {
    if n > 99 {
        "99+".into()
    } else {
        n.to_string().into()
    }
}

pub fn nav_count_pill(p: impl Palette, count: impl Fn() -> usize + 'static) -> AnyElement {
    view()
        .flex_shrink_0()
        .rounded_full()
        .min_w(px(20.))
        .px_1p5()
        .py_0p5()
        .items_center()
        .bg(move || p().primary)
        .child(
            text(move || count_label(count()))
                .tabular_nums()
                .text_size(crate::scaled_text(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || p().on_primary),
        )
        .into_element()
}

struct Disclosure {
    expanded: Box<dyn Fn() -> bool>,
    toggle: Box<dyn Fn()>,
}
pub struct NavGroupHeader<P> {
    palette: P,
    label: Box<dyn Fn() -> SharedString>,
    trailing: Option<AnyElement>,
    disclosure: Option<Disclosure>,
    id: Option<SharedString>,
}

pub fn nav_group_header<P: Palette>(
    palette: P,
    label: impl Into<SharedString>,
) -> NavGroupHeader<P> {
    let label = label.into();
    NavGroupHeader {
        palette,
        label: Box::new(move || label.clone()),
        trailing: None,
        disclosure: None,
        id: None,
    }
}
impl<P: Palette> NavGroupHeader<P> {
    pub fn label_fn(mut self, label: impl Fn() -> SharedString + 'static) -> Self {
        self.label = Box::new(label);
        self
    }
    pub fn test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn collapsible(
        mut self,
        expanded: impl Fn() -> bool + 'static,
        toggle: impl Fn() + 'static,
    ) -> Self {
        self.disclosure = Some(Disclosure {
            expanded: Box::new(expanded),
            toggle: Box::new(toggle),
        });
        self
    }
    pub fn trailing(mut self, end: impl IntoElement) -> Self {
        self.trailing = Some(end.into_element());
        self
    }
    pub fn completed(self, show: impl Fn() -> bool + 'static) -> Self {
        let p = self.palette;
        self.trailing(when(show, move || {
            view()
                .text_color(move || p().success)
                .child(glyph(icons::CHECK, 14.))
        }))
    }
    pub fn warning(self, show: impl Fn() -> bool + 'static) -> Self {
        let p = self.palette;
        self.trailing(when(show, move || {
            status_dot(|| StatusTone::Warning, p, reduce_motion)
        }))
    }
}
impl<P: Palette> IntoElement for NavGroupHeader<P> {
    fn into_element(self) -> AnyElement {
        let p = self.palette;
        let label = computed(self.label);
        let mut header = view()
            .w_full()
            .flex_row()
            .items_center()
            .gap_2()
            .px_2()
            .py_1p5()
            .text_color(move || p().muted)
            .child(
                text(move || label.get())
                    .min_w_0()
                    .flex_1()
                    .text_size(crate::scaled_text(12.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .children(self.trailing);
        if let Some(Disclosure { expanded, toggle }) = self.disclosure {
            let open = computed(expanded);
            let mut button = feedback(p)
                .w_full()
                .expanded(move || Some(open.get()))
                .on_press(toggle)
                .accessibility_label(move || Some(label.get()));
            if let Some(id) = self.id {
                button = button.test_id(&id);
            }
            button
                .child(
                    header.child(
                        view()
                            .transition_transform()
                            .duration(|| motion::duration(motion::FAST_MS, reduce_motion()))
                            .rotate(move || deg(if open.get() { 90. } else { 0. }))
                            .child(glyph(icons::CHEVRON_RIGHT, 14.)),
                    ),
                )
                .into_element()
        } else {
            if let Some(id) = self.id {
                header = header.test_id(&id);
            }
            header.role(AccessibilityRole::Header).into_element()
        }
    }
}

/// Register each unique key with `row`, then put `indicator` first inside
/// the relative container that owns the supplied element reference.
///
/// ```no_run
/// use nsh_core::prelude::*;
/// use nsh_ui_components::{Palette, nav::Slide};
///
/// fn sidebar(p: impl Palette, current: Signal<u8>, first: AnyElement, second: AnyElement)
///     -> AnyElement {
///     let slide = Slide::default();
///     let container = element_ref();
///     let rows = slide.group(view().child(slide.row(1, first)).child(slide.row(2, second)));
///     view().relative().element_ref(&container)
///         .child(slide.indicator(container, move || current.get(),
///             || window().width.0 < 640., p, || px(6.).into()))
///         .child(rows).into_element()
/// }
/// ```
#[derive(Clone)]
pub struct Slide<K> {
    rows: Rc<RefCell<Vec<(K, ElementRef)>>>,
    moved: Signal<u64>,
}
impl<K> Default for Slide<K> {
    fn default() -> Self {
        Self {
            rows: Default::default(),
            moved: signal(0),
        }
    }
}

impl<K: Copy + PartialEq + 'static> Slide<K> {
    pub fn row(&self, key: K, child: impl IntoElement) -> AnyElement {
        let reference = element_ref();
        let mut rows = self.rows.borrow_mut();
        rows.retain(|(k, _)| *k != key);
        rows.push((key, reference));
        drop(rows);
        self.observed()
            .element_ref(&reference)
            .child(child)
            .into_element()
    }

    pub fn group(&self, child: impl IntoElement) -> AnyElement {
        self.observed().child(child).into_element()
    }

    fn observed(&self) -> nsh_core::element::View {
        let moved = self.moved;
        view().on_layout(move |_: &Bounds<Points>| moved.update(|n| *n = n.wrapping_add(1)))
    }

    /// Call after a visibility change that leaves surrounding bounds unchanged.
    pub fn invalidate(&self) {
        self.moved.update(|n| *n = n.wrapping_add(1));
    }

    pub fn indicator(
        &self,
        container: ElementRef,
        current: impl Fn() -> K + 'static,
        compact: impl Fn() -> bool + 'static,
        p: impl Palette,
        radius: impl Fn() -> Length + 'static,
    ) -> AnyElement {
        let rows = self.rows.clone();
        let moved = self.moved;
        let y = animated_value(0.);
        let geometry = signal(None::<(f32, f32, f32, f32)>);
        let generation = signal(0u64);
        effect(move || {
            let _ = moved.get();
            let _ = window();
            let reduced = reduce_motion();
            let run = generation.get_untracked().wrapping_add(1);
            generation.set(run);
            let key = current();
            let row = rows
                .borrow()
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, r)| *r);
            let Some(row) = row.filter(|_| !compact()) else {
                geometry.set(None);
                return;
            };
            // Layout and selection may change while the renderer answers.
            spawn(async move {
                let at = row.measure();
                let frame = container.measure();
                let pair = (at.await, frame.await);
                if generation.try_get() != Some(run) {
                    return;
                }
                let (Some(at), Some(frame)) = pair else {
                    geometry.set(None);
                    return;
                };
                let (w, h) = (at.frame.size.width.0, at.frame.size.height.0);
                if w <= 0. || h <= 0. {
                    geometry.set(None);
                    return;
                }
                let top = at.page.y.0 - frame.page.y.0;
                let previous = geometry.get_untracked();
                if reduced || previous.is_none() {
                    y.set(top);
                } else if previous.is_some_and(|(_, last, _, _)| last != top) {
                    y.timing(top, motion::BASE_MS, Easing::EaseInOut);
                }
                geometry.set(Some((at.page.x.0 - frame.page.x.0, top, w, h)));
            });
        });
        view()
            .absolute()
            .top_0()
            .left(move || px(geometry.get().unwrap_or_default().0))
            .w(move || px(geometry.get().unwrap_or_default().2))
            .h(move || px(geometry.get().unwrap_or_default().3))
            .bind_translate_y(&y)
            .rounded(radius)
            .bg(move || p().inset)
            .pointer_events(PointerEvents::None)
            .accessibility_elements_hidden(true)
            .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_cap_only_after_99() {
        for (n, s) in [(0, "0"), (99, "99"), (100, "99+"), (usize::MAX, "99+")] {
            assert_eq!(count_label(n).as_str(), s);
        }
    }
}
