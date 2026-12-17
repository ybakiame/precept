//! Small metric grids and decorative progress indicators.
use crate::{
    Palette, feedback,
    list::list_surface,
    status::{StatusTone, status_dot},
};
use nsh_core::{
    element::{Text, View},
    prelude::*,
};

pub struct Fact {
    label: Text,
    value: Text,
    detail: Option<Text>,
    mono: bool,
    status: Option<Box<dyn Fn() -> StatusTone>>,
    press: Option<Box<dyn Fn()>>,
    id: Option<SharedString>,
    focus: Option<ElementRef>,
}

pub fn fact(
    label: impl IntoReactive<SharedString>,
    value: impl IntoReactive<SharedString>,
) -> Fact {
    Fact {
        label: text(label),
        value: text(value),
        detail: None,
        mono: false,
        status: None,
        press: None,
        id: None,
        focus: None,
    }
}
impl Fact {
    pub fn detail(mut self, value: impl IntoReactive<SharedString>) -> Self {
        self.detail = Some(text(value));
        self
    }
    pub fn detail_mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn status(self, tone: StatusTone) -> Self {
        self.status_fn(move || tone)
    }
    pub fn status_fn(mut self, tone: impl Fn() -> StatusTone + 'static) -> Self {
        self.status = Some(Box::new(tone));
        self
    }
    pub fn on_press(mut self, press: impl Fn() + 'static) -> Self {
        self.press = Some(Box::new(press));
        self
    }
    /// Let a host attach its platform keyboard activation to the same button.
    pub fn focus_ref(mut self, reference: ElementRef) -> Self {
        self.focus = Some(reference);
        self
    }
    pub fn test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = Some(id.into());
        self
    }

    fn render(self, p: impl Palette) -> AnyElement {
        let muted = move || p().muted;
        let mut cell = view()
            .flex_1()
            .w_full()
            .min_w_0()
            .gap_1()
            .px_4()
            .py_3()
            .child(
                self.label
                    .text_size(crate::scaled_text(12.))
                    .text_color(muted),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .children(self.status.map(|tone| status_dot(tone, p, reduce_motion)))
                    .child(
                        self.value
                            .text_size(crate::scaled_text(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .tabular_nums()
                            .text_color(move || p().text),
                    ),
            );
        if let Some(detail) = self.detail {
            let detail = if self.mono {
                detail.font_family("monospace")
            } else {
                detail
            };
            cell = cell.child(detail.text_size(crate::scaled_text(12.)).text_color(muted));
        }
        if let Some(press) = self.press {
            let mut button = feedback(p).flex_1().on_press(press);
            if let Some(reference) = self.focus {
                button = button.element_ref(&reference);
            }
            if let Some(id) = self.id {
                button = button.test_id(&id);
            }
            button.child(cell).into_element()
        } else {
            if let Some(id) = self.id {
                cell = cell.test_id(&id);
            }
            cell.into_element()
        }
    }
}

pub struct FactStrip<P> {
    palette: P,
    body: View,
    facts: Vec<Fact>,
}

pub fn fact_strip<P: Palette>(palette: P, radius: impl Fn() -> Length + 'static) -> FactStrip<P> {
    FactStrip {
        palette,
        body: list_surface(palette, radius)
            .flex_row()
            .flex_wrap()
            .items_stretch(),
        facts: vec![],
    }
}
impl<P> FactStrip<P> {
    pub fn fact(mut self, fact: Fact) -> Self {
        self.facts.push(fact);
        self
    }
}

fn columns(n: usize, width: f32) -> usize {
    if width < 960. { n.min(2) } else { n }
}
impl<P: Palette> IntoElement for FactStrip<P> {
    fn into_element(self) -> AnyElement {
        let p = self.palette;
        let n = self.facts.len();
        let cols = computed(move || columns(n, window().width.0));
        self.body
            .children(self.facts.into_iter().enumerate().map(move |(i, cell)| {
                view()
                    .min_w_0()
                    .flex_shrink_0()
                    .w(move || relative(1. / cols.get() as f32))
                    .border_l(move || px(if i.is_multiple_of(cols.get()) { 0. } else { 1. }))
                    .border_t(move || px(if i >= cols.get() { 1. } else { 0. }))
                    .border_color(move || p().hairline)
                    .child(cell.render(p))
            }))
            .into_element()
    }
}

// Largest remainders keep the total exact. Widen before summing or scaling.
fn segments(counts: [usize; 3]) -> [usize; 3] {
    const CAP: u128 = 24;
    let total: u128 = counts.iter().map(|&n| n as u128).sum();
    if total <= CAP {
        return counts;
    }
    let scaled = counts.map(|n| n as u128 * CAP);
    let mut result = scaled.map(|n| (n / total) as usize);
    let mut order = [0, 1, 2];
    order.sort_by_key(|&i| std::cmp::Reverse(scaled[i] % total));
    for &i in order
        .iter()
        .take(CAP as usize - result.iter().sum::<usize>())
    {
        result[i] += 1;
    }
    result
}

/// Pair this decorative bar with readable counts. A zero total occupies no space.
pub fn progress_bar(p: impl Palette, done: usize, doing: usize, todo: usize) -> AnyElement {
    let [done, doing, todo] = segments([done, doing, todo]);
    let bar = view().accessibility_elements_hidden(true);
    if done + doing + todo == 0 {
        return bar.hidden().into_element();
    }
    let segment = move |i| {
        view().flex_1().h_full().rounded_full().bg(move || {
            let p = p();
            if i < done {
                p.success
            } else if i < done + doing {
                p.primary
            } else {
                p.inset
            }
        })
    };
    bar.flex_row()
        .h(px(4.))
        .w(px(120.))
        .gap(px(3.))
        .flex_shrink_0()
        .children((0..done + doing + todo).map(segment))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_follows_window_width() {
        assert_eq!(columns(5, 960.), 5);
        assert_eq!(columns(5, 959.9), 2);
        assert_eq!(columns(1, 480.), 1);
    }
    #[test]
    fn proportion_and_capacity() {
        assert_eq!(segments([0; 3]), [0; 3]);
        assert_eq!(segments([12, 10, 2]), [12, 10, 2]);
        assert_eq!(segments([100, 50, 50]), [12, 6, 6]);
        assert_eq!(segments([1, 1, 23]), [1, 1, 22]);
        assert_eq!(segments([usize::MAX; 3]), [8; 3]);
        assert_eq!(segments([0, usize::MAX, 0]), [0, 24, 0]);
    }
}
